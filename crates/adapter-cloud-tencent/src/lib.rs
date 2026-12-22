//! Tencent Cloud adapter (CVM instances + Billing product summary).
//!
//! Signing: TC3-HMAC-SHA256.

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use cloud_common::{hmac_sha256, http_client, sha256_hex};
use domain::{CloudCostItem, CloudCostSummary, CloudInstance};
use ports::{CloudCredentials, CloudProvider, PortError};
use serde_json::{Value, json};

const DEFAULT_REGIONS: [&str; 5] = [
    "ap-guangzhou",
    "ap-shanghai",
    "ap-beijing",
    "ap-chengdu",
    "ap-nanjing",
];
const PAGE_SIZE: u64 = 100;
const MAX_PAGES: u64 = 100;

pub struct TencentCloud {
    client: reqwest::Client,
}

impl TencentCloud {
    pub fn new() -> Self {
        Self {
            client: http_client(),
        }
    }
}

impl Default for TencentCloud {
    fn default() -> Self {
        Self::new()
    }
}

pub fn canonical_request(host: &str, payload: &str) -> String {
    let payload_hash = sha256_hex(payload.as_bytes());
    format!(
        "POST\n/\n\ncontent-type:application/json; charset=utf-8\nhost:{host}\n\ncontent-type;host\n{payload_hash}"
    )
}

/// Returns the TC3 Authorization header value.
pub fn sign_tc3(
    secret_id: &str,
    secret_key: &str,
    service: &str,
    host: &str,
    payload: &str,
    timestamp: i64,
) -> String {
    let date = DateTime::from_timestamp(timestamp, 0)
        .unwrap_or_else(Utc::now)
        .format("%Y-%m-%d")
        .to_string();
    let canonical = canonical_request(host, payload);
    let string_to_sign = format!(
        "TC3-HMAC-SHA256\n{timestamp}\n{date}/{service}/tc3_request\n{}",
        sha256_hex(canonical.as_bytes())
    );
    let secret_date = hmac_sha256(format!("TC3{secret_key}").as_bytes(), date.as_bytes());
    let secret_service = hmac_sha256(&secret_date, service.as_bytes());
    let secret_signing = hmac_sha256(&secret_service, b"tc3_request");
    let signature = hex::encode(hmac_sha256(&secret_signing, string_to_sign.as_bytes()));
    format!(
        "TC3-HMAC-SHA256 Credential={secret_id}/{date}/{service}/tc3_request, SignedHeaders=content-type;host, Signature={signature}"
    )
}

async fn call_api(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    service: &str,
    version: &str,
    action: &str,
    region: Option<&str>,
    body: Value,
) -> Result<Value, PortError> {
    let host = format!("{service}.tencentcloudapi.com");
    let timestamp = Utc::now().timestamp();
    let payload = serde_json::to_string(&body)
        .map_err(|e| PortError::Cloud(format!("tencent encode request: {e}")))?;
    let authorization = sign_tc3(
        &creds.access_key_id,
        &creds.secret_access_key,
        service,
        &host,
        &payload,
        timestamp,
    );
    let mut request = client
        .post(format!("https://{host}/"))
        .header("Authorization", authorization)
        .header("Content-Type", "application/json; charset=utf-8")
        .header("X-TC-Action", action)
        .header("X-TC-Timestamp", timestamp.to_string())
        .header("X-TC-Version", version);
    if let Some(region) = region {
        if !region.is_empty() {
            request = request.header("X-TC-Region", region);
        }
    }
    let response = request
        .body(payload)
        .send()
        .await
        .map_err(|e| PortError::Cloud(format!("tencent request failed: {e}")))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|e| PortError::Cloud(format!("tencent read body failed: {e}")))?;
    let json: Value = serde_json::from_str(&text).map_err(|e| {
        PortError::Cloud(format!(
            "tencent invalid JSON (HTTP {status}): {e}; body={}",
            truncate(&text, 300)
        ))
    })?;
    if !status.is_success() {
        let code = json.pointer("/Response/Error/Code").and_then(|v| v.as_str()).unwrap_or("Error");
        let message = json.pointer("/Response/Error/Message").and_then(|v| v.as_str()).unwrap_or("");
        return Err(PortError::Cloud(format!(
            "tencent HTTP {status}: {code}: {message}"
        )));
    }
    if let Some(error) = json.pointer("/Response/Error") {
        let code = error["Code"].as_str().unwrap_or("Error");
        let message = error["Message"].as_str().unwrap_or("");
        return Err(PortError::Cloud(format!(
            "tencent API error {code}: {message}"
        )));
    }
    Ok(json["Response"].clone())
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

fn first_string_array(value: &Value) -> Option<String> {
    value
        .as_array()?
        .iter()
        .filter_map(|v| v.as_str())
        .find(|s| !s.is_empty())
        .map(str::to_string)
}

fn num_value(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

pub fn parse_instances_response(response: &Value, region: &str) -> (Vec<CloudInstance>, u64) {
    let items = response["InstanceSet"].as_array().cloned().unwrap_or_default();
    let total = response["TotalCount"].as_u64().unwrap_or(items.len() as u64);
    let instances = items
        .iter()
        .map(|item| {
            let instance_id = item["InstanceId"].as_str().unwrap_or_default().to_string();
            let name = item["InstanceName"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(&instance_id)
                .to_string();
            let mut tags = BTreeMap::new();
            if let Some(list) = item["Tags"].as_array() {
                for tag in list {
                    if let (Some(k), Some(v)) = (tag["Key"].as_str(), tag["Value"].as_str()) {
                        tags.insert(k.to_string(), v.to_string());
                    }
                }
            }
            CloudInstance {
                provider: "tencent".to_string(),
                account_id: String::new(),
                instance_id,
                name,
                region: region.to_string(),
                zone: item.pointer("/Placement/Zone").and_then(|v| v.as_str()).map(str::to_string),
                instance_type: item["InstanceType"].as_str().map(str::to_string),
                status: item["InstanceState"]
                    .as_str()
                    .or_else(|| item["Status"].as_str())
                    .unwrap_or("UNKNOWN")
                    .to_string(),
                public_ip: first_string_array(&item["PublicIpAddresses"]),
                private_ip: first_string_array(&item["PrivateIpAddresses"]),
                os_name: item["OsName"]
                    .as_str()
                    .or_else(|| item["OSName"].as_str())
                    .map(str::to_string),
                tags,
                fetched_at: Utc::now(),
            }
        })
        .collect();
    (instances, total)
}

/// Billing period string `YYYY-MM` → (begin_time, end_time).
pub fn period_bounds(period: &str) -> Result<(String, String), PortError> {
    let start = NaiveDate::parse_from_str(&format!("{period}-01"), "%Y-%m-%d")
        .map_err(|_| PortError::Cloud(format!("invalid billing period '{period}' (expected YYYY-MM)")))?;
    let next_month = if start.month() == 12 {
        NaiveDate::from_ymd_opt(start.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(start.year(), start.month() + 1, 1)
    }
    .ok_or_else(|| PortError::Cloud("invalid billing period".into()))?;
    let end = next_month
        .pred_opt()
        .ok_or_else(|| PortError::Cloud("invalid billing period".into()))?;
    Ok((
        format!("{} 00:00:00", start.format("%Y-%m-%d")),
        format!("{} 23:59:59", end.format("%Y-%m-%d")),
    ))
}

use chrono::Datelike;

pub fn parse_cost_response(response: &Value) -> Result<(Vec<CloudCostItem>, f64), PortError> {
    if let Some(ready) = response["Ready"].as_i64() {
        if ready == 0 {
            return Err(PortError::Cloud(
                "tencent bill is not ready yet for this period".into(),
            ));
        }
    }
    let items = response["SummaryOverview"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut by_product: BTreeMap<String, f64> = BTreeMap::new();
    let mut total = 0.0;
    for item in &items {
        let product = item["BusinessCodeName"]
            .as_str()
            .or_else(|| item["BusinessCode"].as_str())
            .unwrap_or("unknown")
            .to_string();
        let amount = {
            if let Some(total_value) = item.get("Total").and_then(num_value) {
                total_value
            } else {
                ["CashPayAmount", "VoucherPayAmount", "IncentivePayAmount", "TransferPayAmount"]
                    .iter()
                    .filter_map(|key| item.get(*key).and_then(num_value))
                    .sum::<f64>()
            }
        };
        *by_product.entry(product).or_insert(0.0) += amount;
        total += amount;
    }
    let items_out = by_product
        .into_iter()
        .map(|(product, amount)| CloudCostItem {
            product,
            amount: round2(amount),
        })
        .collect();
    Ok((items_out, round2(total)))
}

#[async_trait]
impl CloudProvider for TencentCloud {
    fn provider(&self) -> &'static str {
        "tencent"
    }

    async fn list_instances(
        &self,
        creds: &CloudCredentials,
        regions: &[String],
    ) -> Result<Vec<CloudInstance>, PortError> {
        let regions: Vec<String> = if regions.is_empty() {
            DEFAULT_REGIONS.iter().map(|s| s.to_string()).collect()
        } else {
            regions.to_vec()
        };
        let mut out = Vec::new();
        for region in regions {
            let mut offset = 0u64;
            let mut pages = 0u64;
            let mut fetched = 0u64;
            loop {
                let response = call_api(
                    &self.client,
                    creds,
                    "cvm",
                    "2017-03-12",
                    "DescribeInstances",
                    Some(&region),
                    json!({ "Offset": offset, "Limit": PAGE_SIZE }),
                )
                .await?;
                let (batch, total) = parse_instances_response(&response, &region);
                let count = batch.len() as u64;
                fetched += count;
                out.extend(batch);
                pages += 1;
                if count < PAGE_SIZE || fetched >= total || pages >= MAX_PAGES {
                    break;
                }
                offset += PAGE_SIZE;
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
            .unwrap_or(DEFAULT_REGIONS[0]);
        let response = call_api(
            &self.client,
            creds,
            "cvm",
            "2017-03-12",
            "DescribeInstances",
            Some(region),
            json!({ "Offset": 0, "Limit": 1 }),
        )
        .await?;
        let total = response["TotalCount"].as_u64().unwrap_or(0);
        Ok(format!(
            "连接成功：腾讯云鉴权通过，{region} 共 {total} 台 CVM 实例"
        ))
    }

    async fn get_costs(
        &self,
        creds: &CloudCredentials,
        period: &str,
        region_hint: Option<&str>,
    ) -> Result<CloudCostSummary, PortError> {
        let (begin_time, end_time) = period_bounds(period)?;
        let region = region_hint.unwrap_or("ap-guangzhou");
        let response = call_api(
            &self.client,
            creds,
            "billing",
            "2018-07-09",
            "DescribeBillSummaryByProduct",
            Some(region),
            json!({ "BeginTime": begin_time, "EndTime": end_time }),
        )
        .await?;
        let (by_product, total) = parse_cost_response(&response)?;
        Ok(CloudCostSummary {
            provider: "tencent".to_string(),
            period: period.to_string(),
            currency: "CNY".to_string(),
            total,
            by_product,
            fetched_at: Utc::now(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tc3_signature_format() {
        let auth = sign_tc3(
            "AKID",
            "SECRET",
            "cvm",
            "cvm.tencentcloudapi.com",
            "{\"Limit\":10}",
            1700000000,
        );
        assert!(auth.starts_with(
            "TC3-HMAC-SHA256 Credential=AKID/2023-11-14/cvm/tc3_request, SignedHeaders=content-type;host, Signature="
        ));
        let sig = auth.rsplit("Signature=").next().unwrap();
        assert_eq!(sig.len(), 64);
        assert!(sig.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn period_bounds_handles_month_lengths() {
        assert_eq!(
            period_bounds("2024-02").unwrap(),
            ("2024-02-01 00:00:00".to_string(), "2024-02-29 23:59:59".to_string())
        );
        assert_eq!(
            period_bounds("2026-12").unwrap(),
            ("2026-12-01 00:00:00".to_string(), "2026-12-31 23:59:59".to_string())
        );
        assert!(period_bounds("2026-13").is_err());
        assert!(period_bounds("bad").is_err());
    }

    #[test]
    fn parses_instances_fixture() {
        let response = json!({
            "TotalCount": 1,
            "InstanceSet": [{
                "InstanceId": "ins-abc",
                "InstanceName": "api-1",
                "Placement": { "Zone": "ap-guangzhou-3" },
                "InstanceType": "S5.MEDIUM4",
                "InstanceState": "RUNNING",
                "OsName": "Ubuntu 22.04",
                "PublicIpAddresses": ["43.1.2.3"],
                "PrivateIpAddresses": ["10.0.0.8"],
                "Tags": [{ "Key": "team", "Value": "core" }]
            }]
        });
        let (instances, total) = parse_instances_response(&response, "ap-guangzhou");
        assert_eq!(total, 1);
        assert_eq!(instances.len(), 1);
        let inst = &instances[0];
        assert_eq!(inst.instance_id, "ins-abc");
        assert_eq!(inst.public_ip.as_deref(), Some("43.1.2.3"));
        assert_eq!(inst.private_ip.as_deref(), Some("10.0.0.8"));
        assert_eq!(inst.zone.as_deref(), Some("ap-guangzhou-3"));
        assert_eq!(inst.tags.get("team").map(String::as_str), Some("core"));
    }

    #[test]
    fn parses_cost_fixture() {
        let response = json!({
            "Ready": 1,
            "SummaryOverview": [
                { "BusinessCode": "cvm", "BusinessCodeName": "云服务器", "CashPayAmount": "100.50", "VoucherPayAmount": "9.50", "IncentivePayAmount": "0.00", "TransferPayAmount": "0.00" },
                { "BusinessCode": "cos", "BusinessCodeName": "对象存储", "Total": "20.00" }
            ]
        });
        let (items, total) = parse_cost_response(&response).unwrap();
        assert_eq!(total, 130.0);
        assert_eq!(items.len(), 2);
        let not_ready = json!({ "Ready": 0 });
        assert!(parse_cost_response(&not_ready).is_err());
    }
}
