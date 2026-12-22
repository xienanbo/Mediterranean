//! Alibaba Cloud adapter (ECS instances + BSS account bill).
//!
//! Signing: RPC style HMAC-SHA1 (SignatureVersion 1.0).

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::Utc;
use cloud_common::{base64_encode, hmac_sha1, http_client, percent_encode};
use domain::{CloudCostItem, CloudCostSummary, CloudInstance};
use ports::{CloudCredentials, CloudProvider, PortError};
use serde_json::Value;
use uuid::Uuid;

const ECS_VERSION: &str = "2014-05-26";
const BSS_VERSION: &str = "2017-12-14";
const PAGE_SIZE: u64 = 100;
const MAX_PAGES: u64 = 100;

pub struct AliyunCloud {
    client: reqwest::Client,
}

impl AliyunCloud {
    pub fn new() -> Self {
        Self {
            client: http_client(),
        }
    }
}

impl Default for AliyunCloud {
    fn default() -> Self {
        Self::new()
    }
}

fn rpc_params(
    action: &str,
    version: &str,
    creds: &CloudCredentials,
    extra: &[(&str, String)],
) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    map.insert("AccessKeyId".into(), creds.access_key_id.clone());
    map.insert("Action".into(), action.into());
    map.insert("Format".into(), "JSON".into());
    map.insert("SignatureMethod".into(), "HMAC-SHA1".into());
    map.insert("SignatureNonce".into(), Uuid::new_v4().to_string());
    map.insert("SignatureVersion".into(), "1.0".into());
    map.insert(
        "Timestamp".into(),
        Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
    );
    map.insert("Version".into(), version.into());
    for (key, value) in extra {
        map.insert((*key).to_string(), value.clone());
    }
    map
}

pub fn canonicalized_query(params: &BTreeMap<String, String>) -> String {
    params
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn sign_rpc(method: &str, params: &BTreeMap<String, String>, access_key_secret: &str) -> String {
    let canonical = canonicalized_query(params);
    let string_to_sign = format!(
        "{}&{}&{}",
        method.to_uppercase(),
        percent_encode("/"),
        percent_encode(&canonical)
    );
    let signing_key = format!("{access_key_secret}&");
    base64_encode(&hmac_sha1(
        signing_key.as_bytes(),
        string_to_sign.as_bytes(),
    ))
}

async fn call_rpc(
    client: &reqwest::Client,
    endpoint: &str,
    mut params: BTreeMap<String, String>,
    access_key_secret: &str,
) -> Result<Value, PortError> {
    let signature = sign_rpc("GET", &params, access_key_secret);
    params.insert("Signature".to_string(), signature);
    let url = format!("{endpoint}?{}", canonicalized_query(&params));
    let response = client
        .get(&url)
        .send()
        .await
        .map_err(|e| PortError::Cloud(format!("aliyun request failed: {e}")))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|e| PortError::Cloud(format!("aliyun read body failed: {e}")))?;
    let json: Value = serde_json::from_str(&text).map_err(|e| {
        PortError::Cloud(format!(
            "aliyun invalid JSON (HTTP {status}): {e}; body={}",
            truncate(&text, 300)
        ))
    })?;
    if !status.is_success() {
        let code = json["Code"].as_str().unwrap_or("Error");
        let message = json["Message"].as_str().unwrap_or("");
        return Err(PortError::Cloud(format!(
            "aliyun HTTP {status}: {code}: {message}"
        )));
    }
    if let Some(code) = json.get("Code").and_then(|v| v.as_str()) {
        if code != "Success" && code != "200" {
            let message = json.get("Message").and_then(|v| v.as_str()).unwrap_or("");
            return Err(PortError::Cloud(format!(
                "aliyun API error {code}: {message}"
            )));
        }
    }
    Ok(json)
}

fn truncate(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut cut = max;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}…", &text[..cut])
}

fn first_ip(value: Option<&Value>) -> Option<String> {
    let value = value?;
    if let Some(s) = value.as_str() {
        return if s.is_empty() {
            None
        } else {
            Some(s.to_string())
        };
    }
    value
        .as_array()?
        .iter()
        .find_map(|item| item.as_str().filter(|s| !s.is_empty()).map(str::to_string))
}

fn num_field(value: &Value, key: &str) -> Option<f64> {
    match value.get(key)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn parse_instance(item: &Value, fallback_region: &str) -> CloudInstance {
    let instance_id = item["InstanceId"].as_str().unwrap_or_default().to_string();
    let name = item["InstanceName"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(&instance_id)
        .to_string();
    let public_ip = first_ip(item.pointer("/PublicIpAddress/IpAddress"))
        .or_else(|| first_ip(item.pointer("/EipAddress/IpAddress")));
    let private_ip = first_ip(item.pointer("/VpcAttributes/PrivateIpAddress/IpAddress"))
        .or_else(|| first_ip(item.pointer("/InnerIpAddress/IpAddress")));
    let mut tags = BTreeMap::new();
    if let Some(list) = item.pointer("/Tags/Tag").and_then(|v| v.as_array()) {
        for tag in list {
            if let (Some(k), Some(v)) = (tag["TagKey"].as_str(), tag["TagValue"].as_str()) {
                tags.insert(k.to_string(), v.to_string());
            }
        }
    }
    CloudInstance {
        provider: "aliyun".to_string(),
        account_id: String::new(),
        instance_id,
        name,
        region: item["RegionId"]
            .as_str()
            .unwrap_or(fallback_region)
            .to_string(),
        zone: item["ZoneId"].as_str().map(String::from),
        instance_type: item["InstanceType"].as_str().map(String::from),
        status: item["Status"].as_str().unwrap_or("UNKNOWN").to_string(),
        public_ip,
        private_ip,
        os_name: item["OSName"].as_str().map(String::from),
        tags,
        fetched_at: Utc::now(),
    }
}

pub fn parse_instances_response(json: &Value, region: &str) -> (Vec<CloudInstance>, u64) {
    let items = json
        .pointer("/Instances/Instance")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let total = json["TotalCount"].as_u64().unwrap_or(items.len() as u64);
    let instances = items.iter().map(|item| parse_instance(item, region)).collect();
    (instances, total)
}

pub fn parse_cost_response(json: &Value) -> Result<(Vec<CloudCostItem>, f64, u64), PortError> {
    if json.get("Success").and_then(|v| v.as_bool()) == Some(false) {
        let message = json["Message"].as_str().unwrap_or("");
        return Err(PortError::Cloud(format!("aliyun billing error: {message}")));
    }
    let data = &json["Data"];
    let items = data
        .pointer("/Items/Item")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut by_product: BTreeMap<String, f64> = BTreeMap::new();
    let mut total = 0.0;
    for item in &items {
        let product = item["ProductName"]
            .as_str()
            .or_else(|| item["ProductCode"].as_str())
            .unwrap_or("unknown")
            .to_string();
        let amount = num_field(item, "PretaxAmount")
            .or_else(|| num_field(item, "PaymentAmount"))
            .unwrap_or(0.0);
        *by_product.entry(product).or_insert(0.0) += amount;
        total += amount;
    }
    let total_count = data["TotalCount"].as_u64().unwrap_or(items.len() as u64);
    let items_out = by_product
        .into_iter()
        .map(|(product, amount)| CloudCostItem {
            product,
            amount: round2(amount),
        })
        .collect();
    Ok((items_out, round2(total), total_count))
}

#[async_trait]
impl CloudProvider for AliyunCloud {
    fn provider(&self) -> &'static str {
        "aliyun"
    }

    async fn list_instances(
        &self,
        creds: &CloudCredentials,
        regions: &[String],
    ) -> Result<Vec<CloudInstance>, PortError> {
        let regions: Vec<String> = if regions.is_empty() {
            describe_regions(&self.client, creds).await?
        } else {
            regions.to_vec()
        };
        let mut out = Vec::new();
        for region in regions {
            let endpoint = format!("https://ecs.{region}.aliyuncs.com/");
            let mut page = 1u64;
            let mut fetched_in_region = 0u64;
            loop {
                let params = rpc_params(
                    "DescribeInstances",
                    ECS_VERSION,
                    creds,
                    &[
                        ("RegionId", region.clone()),
                        ("PageSize", PAGE_SIZE.to_string()),
                        ("PageNumber", page.to_string()),
                    ],
                );
                let json = call_rpc(&self.client, &endpoint, params, &creds.secret_access_key).await?;
                let items = json
                    .pointer("/Instances/Instance")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                if items.is_empty() {
                    break;
                }
                for item in &items {
                    out.push(parse_instance(item, &region));
                }
                fetched_in_region += items.len() as u64;
                let total = json["TotalCount"].as_u64().unwrap_or(0);
                if items.len() < PAGE_SIZE as usize
                    || (total > 0 && fetched_in_region >= total)
                    || page >= MAX_PAGES
                {
                    break;
                }
                page += 1;
            }
        }
        Ok(out)
    }

    async fn test_connection(
        &self,
        creds: &CloudCredentials,
        regions: &[String],
    ) -> Result<String, PortError> {
        let region = regions
            .first()
            .map(String::as_str)
            .unwrap_or("cn-hangzhou");
        let params = rpc_params(
            "DescribeInstances",
            ECS_VERSION,
            creds,
            &[
                ("RegionId", region.to_string()),
                ("PageSize", "1".to_string()),
                ("PageNumber", "1".to_string()),
            ],
        );
        let json = call_rpc(
            &self.client,
            &format!("https://ecs.{region}.aliyuncs.com/"),
            params,
            &creds.secret_access_key,
        )
        .await?;
        let total = json["TotalCount"].as_u64().unwrap_or(0);
        Ok(format!(
            "连接成功：阿里云鉴权通过，{region} 共 {total} 台 ECS 实例"
        ))
    }

    async fn get_costs(
        &self,
        creds: &CloudCredentials,
        period: &str,
        _region_hint: Option<&str>,
    ) -> Result<CloudCostSummary, PortError> {
        let mut page = 1u64;
        let mut by_product: BTreeMap<String, f64> = BTreeMap::new();
        let mut total = 0.0;
        loop {
            let params = rpc_params(
                "QueryAccountBill",
                BSS_VERSION,
                creds,
                &[
                    ("BillingCycle", period.to_string()),
                    ("PageNum", page.to_string()),
                    ("PageSize", PAGE_SIZE.to_string()),
                ],
            );
            let json = call_rpc(
                &self.client,
                "https://business.aliyuncs.com/",
                params,
                &creds.secret_access_key,
            )
            .await?;
            let (items, page_total, total_count) = parse_cost_response(&json)?;
            for item in &items {
                *by_product.entry(item.product.clone()).or_insert(0.0) += item.amount;
            }
            total += page_total;
            let raw_items = json
                .pointer("/Data/Items/Item")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            if raw_items < PAGE_SIZE as usize || page * PAGE_SIZE >= total_count || page >= MAX_PAGES {
                break;
            }
            page += 1;
        }
        let by_product = by_product
            .into_iter()
            .map(|(product, amount)| CloudCostItem {
                product,
                amount: round2(amount),
            })
            .collect();
        Ok(CloudCostSummary {
            provider: "aliyun".to_string(),
            period: period.to_string(),
            currency: "CNY".to_string(),
            total: round2(total),
            by_product,
            fetched_at: Utc::now(),
        })
    }
}

async fn describe_regions(
    client: &reqwest::Client,
    creds: &CloudCredentials,
) -> Result<Vec<String>, PortError> {
    let params = rpc_params("DescribeRegions", ECS_VERSION, creds, &[]);
    let json = call_rpc(client, "https://ecs.aliyuncs.com/", params, &creds.secret_access_key).await?;
    let regions = json
        .pointer("/Regions/Region")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["RegionId"].as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if regions.is_empty() {
        return Err(PortError::Cloud(
            "aliyun DescribeRegions returned no regions".into(),
        ));
    }
    Ok(regions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn canonical_query_sorted_and_encoded() {
        let mut params = BTreeMap::new();
        params.insert("Format".into(), "JSON".into());
        params.insert("Action".into(), "DescribeInstances".into());
        params.insert("RegionId".into(), "cn-hangzhou".into());
        params.insert("Timestamp".into(), "2026-12-16T00:00:00Z".into());
        assert_eq!(
            canonicalized_query(&params),
            "Action=DescribeInstances&Format=JSON&RegionId=cn-hangzhou&Timestamp=2026-12-16T00%3A00%3A00Z"
        );
    }

    #[test]
    fn rpc_signature_is_stable() {
        let mut params = BTreeMap::new();
        params.insert("Action".into(), "DescribeRegions".into());
        params.insert("AccessKeyId".into(), "testid".into());
        params.insert("Format".into(), "JSON".into());
        params.insert("SignatureMethod".into(), "HMAC-SHA1".into());
        params.insert("SignatureNonce".into(), "nonce-1".into());
        params.insert("SignatureVersion".into(), "1.0".into());
        params.insert("Timestamp".into(), "2026-12-16T00:00:00Z".into());
        params.insert("Version".into(), "2014-05-26".into());
        let sig = sign_rpc("GET", &params, "testsecret");
        // base64 of 20-byte HMAC-SHA1 ends with '='
        assert!(sig.ends_with('='));
        assert_eq!(sig.len(), 28);
        assert_eq!(sig, sign_rpc("GET", &params, "testsecret"));
    }

    #[test]
    fn parses_instances_fixture() {
        let json = json!({
            "TotalCount": 1,
            "Instances": {
                "Instance": [{
                    "InstanceId": "i-bp123",
                    "InstanceName": "web-1",
                    "RegionId": "cn-hangzhou",
                    "ZoneId": "cn-hangzhou-h",
                    "InstanceType": "ecs.t6-c1m1.large",
                    "Status": "Running",
                    "OSName": "Ubuntu 24.04",
                    "PublicIpAddress": { "IpAddress": ["47.1.2.3"] },
                    "VpcAttributes": { "PrivateIpAddress": { "IpAddress": ["10.0.0.5"] } },
                    "Tags": { "Tag": [{ "TagKey": "env", "TagValue": "prod" }] }
                }]
            }
        });
        let (instances, total) = parse_instances_response(&json, "cn-hangzhou");
        assert_eq!(total, 1);
        assert_eq!(instances.len(), 1);
        let inst = &instances[0];
        assert_eq!(inst.instance_id, "i-bp123");
        assert_eq!(inst.public_ip.as_deref(), Some("47.1.2.3"));
        assert_eq!(inst.private_ip.as_deref(), Some("10.0.0.5"));
        assert_eq!(inst.tags.get("env").map(String::as_str), Some("prod"));
        assert_eq!(inst.status, "Running");
    }

    #[test]
    fn parses_cost_fixture() {
        let json = json!({
            "Success": true,
            "Data": {
                "TotalCount": 2,
                "Items": {
                    "Item": [
                        { "ProductName": "云服务器 ECS", "PretaxAmount": 120.5 },
                        { "ProductName": "云数据库 RDS", "PretaxAmount": "79.5" }
                    ]
                }
            }
        });
        let (items, total, count) = parse_cost_response(&json).unwrap();
        assert_eq!(count, 2);
        assert_eq!(total, 200.0);
        assert_eq!(items.len(), 2);
        let err = parse_cost_response(&json!({ "Success": false, "Message": "bad cycle" }));
        assert!(err.is_err());
    }
}
