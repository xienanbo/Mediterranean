//! Huawei Cloud adapter (ECS instances + BSS resource fee records).
//!
//! Signing: SDK-HMAC-SHA256.

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use cloud_common::{
    base64_encode, hmac_sha1, hmac_sha256, http_client, percent_encode, sha256_hex,
};
use domain::{
    CloudBalance, CloudBalanceItem, CloudCostItem, CloudCostPoint, CloudCostSummary,
    CloudInstance, CloudInstanceMetrics, CloudRenewalItem, CloudResource,
};
use ports::{CloudCredentials, CloudProvider, PortError};
use serde_json::{Value, json};

const DEFAULT_REGIONS: [&str; 4] = ["cn-north-4", "cn-east-3", "cn-south-1", "cn-southwest-2"];
const PAGE_SIZE: u64 = 100;
const MAX_PAGES: u64 = 100;
const BSS_HOST: &str = "bss.myhuaweicloud.com";

pub struct HuaweiCloud {
    client: reqwest::Client,
}

impl HuaweiCloud {
    pub fn new() -> Self {
        Self {
            client: http_client(),
        }
    }
}

impl Default for HuaweiCloud {
    fn default() -> Self {
        Self::new()
    }
}

fn encode_path(path: &str) -> String {
    path.split('/').map(percent_encode).collect::<Vec<_>>().join("/")
}

pub fn canonical_query(params: &[(&str, String)]) -> String {
    let mut sorted: BTreeMap<&str, &str> = BTreeMap::new();
    for (k, v) in params {
        sorted.insert(*k, v.as_str());
    }
    sorted
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Huawei Cloud requires CanonicalURI to end with `/` even when the request
/// URL path omits it (the API gateway canonicalizes the path with a trailing
/// slash before verifying the signature).
pub fn ensure_canonical_uri_trailing_slash(uri: &str) -> String {
    if uri.ends_with('/') {
        uri.to_string()
    } else {
        format!("{uri}/")
    }
}

pub fn build_canonical_request(
    method: &str,
    canonical_uri: &str,
    canonical_query_string: &str,
    host: &str,
    x_sdk_date: &str,
    payload: &str,
) -> String {
    let payload_hash = sha256_hex(payload.as_bytes());
    let canonical_uri = ensure_canonical_uri_trailing_slash(canonical_uri);
    format!(
        "{method}\n{canonical_uri}\n{canonical_query_string}\nhost:{host}\nx-sdk-date:{x_sdk_date}\n\nhost;x-sdk-date\n{payload_hash}"
    )
}

pub fn sign_sdk(
    access_key_id: &str,
    secret_access_key: &str,
    method: &str,
    host: &str,
    canonical_uri: &str,
    canonical_query_string: &str,
    payload: &str,
    x_sdk_date: &str,
) -> String {
    let canonical = build_canonical_request(
        method,
        canonical_uri,
        canonical_query_string,
        host,
        x_sdk_date,
        payload,
    );
    let string_to_sign = format!(
        "SDK-HMAC-SHA256\n{x_sdk_date}\n{}",
        sha256_hex(canonical.as_bytes())
    );
    let signature = hex::encode(hmac_sha256(
        secret_access_key.as_bytes(),
        string_to_sign.as_bytes(),
    ));
    format!(
        "SDK-HMAC-SHA256 Access={access_key_id}, SignedHeaders=host;x-sdk-date, Signature={signature}"
    )
}

async fn huawei_get(
    client: &reqwest::Client,
    host: &str,
    path: &str,
    query_params: &[(&str, String)],
    creds: &CloudCredentials,
) -> Result<Value, PortError> {
    let date = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let query = canonical_query(query_params);
    let canonical_uri = encode_path(path);
    let authorization = sign_sdk(
        &creds.access_key_id,
        &creds.secret_access_key,
        "GET",
        host,
        &canonical_uri,
        &query,
        "",
        &date,
    );
    let url = if query.is_empty() {
        format!("https://{host}{canonical_uri}")
    } else {
        format!("https://{host}{canonical_uri}?{query}")
    };
    let response = client
        .get(&url)
        .header("X-Sdk-Date", &date)
        .header("Authorization", &authorization)
        .send()
        .await
        .map_err(|e| PortError::Cloud(format!("huawei request failed: {e}")))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|e| PortError::Cloud(format!("huawei read body failed: {e}")))?;
    let json: Value = serde_json::from_str(&text).map_err(|e| {
        PortError::Cloud(format!(
            "huawei invalid JSON (HTTP {status}): {e}; body={}",
            truncate(&text, 300)
        ))
    })?;
    if !status.is_success() {
        let code = json["error_code"]
            .as_str()
            .or_else(|| json.pointer("/error/code").and_then(|v| v.as_str()))
            .unwrap_or("Error");
        let message = json["error_msg"]
            .as_str()
            .or_else(|| json.pointer("/error/message").and_then(|v| v.as_str()))
            .unwrap_or("");
        return Err(PortError::Cloud(format!(
            "huawei HTTP {status}: {code}: {message} (GET {url})"
        )));
    }
    if json.get("error_code").is_some() || json.get("error").is_some() {
        let code = json["error_code"]
            .as_str()
            .or_else(|| json.pointer("/error/code").and_then(|v| v.as_str()))
            .unwrap_or("Error");
        let message = json["error_msg"]
            .as_str()
            .or_else(|| json.pointer("/error/message").and_then(|v| v.as_str()))
            .unwrap_or("");
        return Err(PortError::Cloud(format!(
            "huawei API error {code}: {message} (GET {url})"
        )));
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

pub fn parse_servers_response(json: &Value, region: &str) -> Vec<CloudInstance> {
    let servers = json["servers"].as_array().cloned().unwrap_or_default();
    servers
        .iter()
        .map(|server| {
            let instance_id = server["id"].as_str().unwrap_or_default().to_string();
            let name = server["name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(&instance_id)
                .to_string();
            let mut public_ip: Option<String> = None;
            let mut private_ip: Option<String> = None;
            if let Some(addresses) = server["addresses"].as_object() {
                for list in addresses.values() {
                    if let Some(items) = list.as_array() {
                        for addr in items {
                            let ip = addr["addr"]
                                .as_str()
                                .filter(|s| !s.is_empty())
                                .map(str::to_string);
                            let kind = addr["OS-EXT-IPS:type"].as_str().unwrap_or("");
                            if kind == "floating" {
                                if public_ip.is_none() {
                                    public_ip = ip;
                                }
                            } else if kind == "fixed" && private_ip.is_none() {
                                private_ip = ip;
                            }
                        }
                    }
                }
            }
            let mut tags = BTreeMap::new();
            if let Some(list) = server["tags"].as_array() {
                for tag in list {
                    if let (Some(k), Some(v)) = (tag["key"].as_str(), tag["value"].as_str()) {
                        tags.insert(k.to_string(), v.to_string());
                    }
                }
            }
            let os_name = server["metadata"]["os_type"]
                .as_str()
                .or_else(|| server["metadata"]["os_name"].as_str())
                .or_else(|| server["os:OS-EXT-SRV-ATTR:os_type"].as_str())
                .map(str::to_string);
            CloudInstance {
                provider: "huawei".to_string(),
                account_id: String::new(),
                instance_id,
                name,
                region: region.to_string(),
                zone: server["OS-EXT-AZ:availability_zone"]
                    .as_str()
                    .or_else(|| server["availability_zone"].as_str())
                    .map(str::to_string),
                instance_type: server["flavor"]["name"].as_str().map(str::to_string),
                status: server["status"].as_str().unwrap_or("UNKNOWN").to_string(),
                public_ip,
                private_ip,
                os_name,
                tags,
                fetched_at: Utc::now(),
            }
        })
        .collect()
}

pub fn parse_cost_response(json: &Value) -> Result<(Vec<CloudCostItem>, f64, u64), PortError> {
    let records = json["fee_records"]
        .as_array()
        .or_else(|| json["feeRecords"].as_array())
        .cloned()
        .unwrap_or_default();
    let total_count = json["total_count"]
        .as_u64()
        .or_else(|| json["totalCount"].as_u64())
        .unwrap_or(records.len() as u64);
    let mut by_product: BTreeMap<String, f64> = BTreeMap::new();
    let mut total = 0.0;
    for record in &records {
        let product = record["product_name"]
            .as_str()
            .or_else(|| record["productName"].as_str())
            .unwrap_or("unknown")
            .to_string();
        let amount = ["amount", "official_amount", "officialAmount"]
            .iter()
            .find_map(|key| record.get(*key).and_then(num_value))
            .unwrap_or(0.0);
        *by_product.entry(product).or_insert(0.0) += amount;
        total += amount;
    }
    let items = by_product
        .into_iter()
        .map(|(product, amount)| CloudCostItem {
            product,
            amount: round2(amount),
        })
        .collect();
    Ok((items, round2(total), total_count))
}

pub fn ecs_servers_detail_path(project_id: &str) -> String {
    format!("/v1/{project_id}/cloudservers/detail")
}

/// BSS (global billing) request helper. Signing mirrors `huawei_get` without
/// appending a trailing slash to the canonical URI.
async fn bss_request(
    client: &reqwest::Client,
    method: &str,
    path: &str,
    query_params: &[(&str, String)],
    body: Option<&str>,
    creds: &CloudCredentials,
) -> Result<Value, PortError> {
    let date = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let query = canonical_query(query_params);
    let canonical_uri = encode_path(path);
    let payload = body.unwrap_or("");
    let authorization = sign_sdk(
        &creds.access_key_id,
        &creds.secret_access_key,
        method,
        BSS_HOST,
        &canonical_uri,
        &query,
        payload,
        &date,
    );
    let url = if query.is_empty() {
        format!("https://{BSS_HOST}{canonical_uri}")
    } else {
        format!("https://{BSS_HOST}{canonical_uri}?{query}")
    };
    let mut req = if method == "POST" {
        client
            .post(&url)
            .header("Content-Type", "application/json")
            .body(payload.to_string())
    } else {
        client.get(&url)
    };
    req = req
        .header("X-Sdk-Date", &date)
        .header("Authorization", &authorization);
    let response = req
        .send()
        .await
        .map_err(|e| PortError::Cloud(format!("huawei request failed ({method} {url}): {e}")))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|e| PortError::Cloud(format!("huawei read body failed ({method} {url}): {e}")))?;
    let json: Value = serde_json::from_str(&text).map_err(|e| {
        PortError::Cloud(format!(
            "huawei invalid JSON (HTTP {status}, {method} {url}): {e}; body={}",
            truncate(&text, 300)
        ))
    })?;
    if !status.is_success() {
        let code = json["error_code"]
            .as_str()
            .or_else(|| json.pointer("/error/code").and_then(|v| v.as_str()))
            .unwrap_or("Error");
        let message = json["error_msg"]
            .as_str()
            .or_else(|| json.pointer("/error/message").and_then(|v| v.as_str()))
            .unwrap_or("");
        return Err(PortError::Cloud(format!(
            "huawei HTTP {status}: {code}: {message} ({method} {url})"
        )));
    }
    if json.get("error_code").and_then(Value::as_str).is_some()
        || json.get("error").is_some()
    {
        let code = json["error_code"]
            .as_str()
            .or_else(|| json.pointer("/error/code").and_then(|v| v.as_str()))
            .unwrap_or("Error");
        let message = json["error_msg"]
            .as_str()
            .or_else(|| json.pointer("/error/message").and_then(|v| v.as_str()))
            .unwrap_or("");
        return Err(PortError::Cloud(format!(
            "huawei API error {code}: {message} ({method} {url})"
        )));
    }
    Ok(json)
}

async fn bss_post(
    client: &reqwest::Client,
    path: &str,
    body: &Value,
    creds: &CloudCredentials,
) -> Result<Value, PortError> {
    let payload = serde_json::to_string(body)
        .map_err(|e| PortError::Cloud(format!("serialize huawei request: {e}")))?;
    bss_request(client, "POST", path, &[], Some(&payload), creds).await
}

fn balance_label(account_type: &str) -> &'static str {
    match account_type {
        "1" => "余额",
        "2" => "信用额度",
        "5" => "奖励金/代金券",
        "7" => "保证金",
        _ => "其他",
    }
}

pub fn parse_balance_response(json: &Value) -> CloudBalance {
    let items = json["account_balances"]
        .as_array()
        .or_else(|| json["accountBalances"].as_array())
        .cloned()
        .unwrap_or_default();
    let mut balance = CloudBalance::default();
    balance.currency = json["currency"]
        .as_str()
        .or_else(|| items.first().and_then(|i| i["currency"].as_str()))
        .unwrap_or("CNY")
        .to_string();
    balance.debt = num_value(&json["debt_amount"])
        .or_else(|| num_value(&json["debtAmount"]))
        .unwrap_or(0.0);
    for item in &items {
        let raw_type = match &item["account_type"] {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => item["accountType"]
                .as_str()
                .map(str::to_string)
                .or_else(|| item["accountType"].as_i64().map(|n| n.to_string()))
                .unwrap_or_default(),
        };
        let amount = num_value(&item["amount"]).unwrap_or(0.0);
        match raw_type.as_str() {
            "1" => balance.cash += amount,
            "2" => balance.credit += amount,
            "5" => balance.voucher += amount,
            "7" => balance.deposit += amount,
            _ => {}
        }
        balance.breakdown.push(CloudBalanceItem {
            account_type: raw_type.clone(),
            label: balance_label(&raw_type).to_string(),
            amount: round2(amount),
        });
    }
    balance.cash = round2(balance.cash);
    balance.credit = round2(balance.credit);
    balance.voucher = round2(balance.voucher);
    balance.deposit = round2(balance.deposit);
    balance.debt = round2(balance.debt);
    balance
}

pub fn expire_policy_label(policy: Option<i64>) -> String {
    match policy {
        Some(0) => "宽限期".to_string(),
        Some(1) => "到期转按需".to_string(),
        Some(2) => "到期自动删除".to_string(),
        Some(3) => "自动续费".to_string(),
        Some(4) => "到期冻结".to_string(),
        Some(5) => "保留期后删除".to_string(),
        _ => "未知策略".to_string(),
    }
}

fn int_field(value: &Value, keys: &[&str]) -> Option<i64> {
    for key in keys {
        if let Some(v) = value.get(*key) {
            if let Some(n) = v.as_i64() {
                return Some(n);
            }
            if let Some(s) = v.as_str().and_then(|s| s.parse::<i64>().ok()) {
                return Some(s);
            }
        }
    }
    None
}

fn str_field_any<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str))
        .filter(|s| !s.is_empty())
}

pub fn parse_renewal_response(json: &Value) -> Vec<CloudRenewalItem> {
    let items = json["data"]
        .as_array()
        .or_else(|| json["resources"].as_array())
        .or_else(|| json["resources"].as_array())
        .cloned()
        .unwrap_or_default();
    let mut out: Vec<CloudRenewalItem> = items
        .iter()
        .filter_map(|item| {
            let resource_id = str_field_any(item, &["resource_id", "resourceId"])?.to_string();
            let expire_time = str_field_any(item, &["expire_time", "expireTime"])?.to_string();
            let policy = int_field(item, &["expire_policy", "expirePolicy"]);
            let expire_policy_label = expire_policy_label(policy);
            let is_main = int_field(item, &["is_main_resource", "isMainResource"])
                .map(|v| v == 1)
                .unwrap_or(true);
            let name = str_field_any(item, &["resource_name", "resourceName"])
                .unwrap_or(&resource_id)
                .to_string();
            Some(CloudRenewalItem {
                resource_id,
                name,
                service_type: str_field_any(item, &["service_type_name", "serviceTypeName"])
                    .unwrap_or("-")
                    .to_string(),
                resource_type: str_field_any(item, &["resource_type_name", "resourceTypeName"])
                    .unwrap_or("-")
                    .to_string(),
                spec: str_field_any(item, &["product_spec_desc", "productSpecDesc"])
                    .map(str::to_string),
                region: str_field_any(item, &["region_code", "regionCode"])
                    .map(str::to_string),
                expire_time,
                days_left: 0,
                auto_renew: policy == Some(3),
                expire_policy_label,
                expire_policy: policy,
                is_main,
                price: None,
                quote_error: None,
            })
        })
        .collect();
    out.sort_by(|a, b| a.expire_time.cmp(&b.expire_time));
    out
}

pub fn parse_cost_points_response(json: &Value) -> Vec<CloudCostPoint> {
    let mut out = Vec::new();
    let entries = json["cost_data"]
        .as_array()
        .or_else(|| json["costData"].as_array())
        .cloned()
        .unwrap_or_default();
    for entry in &entries {
        let dimension = entry["dimensions"]
            .as_array()
            .and_then(|dims| dims.first())
            .and_then(|d| str_field_any(d, &["value", "dimension_value", "dimensionValue"]))
            .unwrap_or("unknown")
            .to_string();
        let costs = entry["costs"].as_array().cloned().unwrap_or_default();
        for cost in &costs {
            let date = str_field_any(cost, &["time_dimension_value", "timeDimensionValue"])
                .unwrap_or("")
                .to_string();
            if date.is_empty() {
                continue;
            }
            let amount = num_value(&cost["amount"])
                .or_else(|| num_value(&cost["official_amount"]))
                .or_else(|| num_value(&cost["officialAmount"]))
                .unwrap_or(0.0);
            out.push(CloudCostPoint {
                date,
                dimension: dimension.clone(),
                amount: round2(amount),
            });
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Generic signed request + extended resource discovery (read-only inventory)
// ---------------------------------------------------------------------------

async fn huawei_request(
    client: &reqwest::Client,
    method: &str,
    host: &str,
    path: &str,
    query_params: &[(&str, String)],
    body: Option<&str>,
    signed_headers: &[(&str, &str)],
    creds: &CloudCredentials,
) -> Result<Value, PortError> {
    let date = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let query = canonical_query(query_params);
    let request_path = encode_path(path);
    let canonical_uri = ensure_canonical_uri_trailing_slash(&request_path);
    let payload = body.unwrap_or("");
    let payload_hash = sha256_hex(payload.as_bytes());

    let mut header_list: Vec<(String, String)> = vec![
        ("host".to_string(), host.to_string()),
        ("x-sdk-date".to_string(), date.clone()),
    ];
    for (k, v) in signed_headers {
        header_list.push((k.to_ascii_lowercase(), v.to_string()));
    }
    header_list.sort_by(|a, b| a.0.cmp(&b.0));
    let canonical_headers: String = header_list
        .iter()
        .map(|(k, v)| format!("{k}:{}\n", v.trim()))
        .collect();
    let signed_names = header_list
        .iter()
        .map(|(k, _)| k.as_str())
        .collect::<Vec<_>>()
        .join(";");
    let canonical = format!(
        "{method}\n{canonical_uri}\n{query}\n{canonical_headers}\n{signed_names}\n{payload_hash}"
    );
    let string_to_sign = format!(
        "SDK-HMAC-SHA256\n{date}\n{}",
        sha256_hex(canonical.as_bytes())
    );
    let signature = hex::encode(hmac_sha256(
        creds.secret_access_key.as_bytes(),
        string_to_sign.as_bytes(),
    ));
    let authorization = format!(
        "SDK-HMAC-SHA256 Access={}, SignedHeaders={signed_names}, Signature={signature}",
        creds.access_key_id
    );
    let url = if query.is_empty() {
        format!("https://{host}{request_path}")
    } else {
        format!("https://{host}{request_path}?{query}")
    };
    let mut req = if method == "POST" {
        client
            .post(&url)
            .header("Content-Type", "application/json")
            .body(payload.to_string())
    } else {
        client.get(&url)
    };
    req = req
        .header("X-Sdk-Date", &date)
        .header("Authorization", &authorization);
    for (k, v) in signed_headers {
        if k.eq_ignore_ascii_case("content-type") {
            req = req.header("Content-Type", *v);
        }
    }
    let response = req
        .send()
        .await
        .map_err(|e| PortError::Cloud(format!("huawei request failed ({method} {url}): {e}")))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|e| PortError::Cloud(format!("huawei read body failed ({method} {url}): {e}")))?;
    let json: Value = serde_json::from_str(&text).map_err(|e| {
        PortError::Cloud(format!(
            "huawei invalid JSON (HTTP {status}, {method} {url}): {e}; body={}",
            truncate(&text, 300)
        ))
    })?;
    if !status.is_success() {
        let code = json["error_code"]
            .as_str()
            .or_else(|| json.pointer("/error/code").and_then(|v| v.as_str()))
            .unwrap_or("Error");
        let message = json["error_msg"]
            .as_str()
            .or_else(|| json.pointer("/error/message").and_then(|v| v.as_str()))
            .unwrap_or("");
        return Err(PortError::Cloud(format!(
            "huawei HTTP {status}: {code}: {message} ({method} {url})"
        )));
    }
    if json.get("error_code").is_some() || json.get("error").is_some() {
        let code = json["error_code"]
            .as_str()
            .or_else(|| json.pointer("/error/code").and_then(|v| v.as_str()))
            .unwrap_or("Error");
        let message = json["error_msg"]
            .as_str()
            .or_else(|| json.pointer("/error/message").and_then(|v| v.as_str()))
            .unwrap_or("");
        return Err(PortError::Cloud(format!(
            "huawei API error {code}: {message} ({method} {url})"
        )));
    }
    Ok(json)
}

fn res(
    resource_type: &str,
    resource_id: impl Into<String>,
    name: Option<&str>,
    region: &str,
    status: Option<&str>,
    data: &Value,
) -> CloudResource {
    let resource_id = resource_id.into();
    let name = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(resource_id.as_str())
        .to_string();
    CloudResource {
        provider: "huawei".to_string(),
        account_id: String::new(),
        resource_type: resource_type.to_string(),
        resource_id,
        name,
        region: region.to_string(),
        status: status.map(str::to_string),
        data: data.clone(),
        fetched_at: Utc::now(),
    }
}

fn array(json: &Value, key: &str) -> Vec<Value> {
    json.get(key)
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
}

fn s<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(|v| v.as_str())
}

async fn fetch_evs(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    region: &str,
    project_id: &str,
) -> Result<Vec<CloudResource>, PortError> {
    let host = format!("evs.{region}.myhuaweicloud.com");
    let json = huawei_request(
        client,
        "GET",
        &host,
        &format!("/v2/{project_id}/cloudvolumes/detail"),
        &[("limit", "1000".to_string())],
        None,
        &[],
        creds,
    )
    .await?;
    Ok(array(&json, "volumes")
        .into_iter()
        .map(|item| {
            let id = s(&item, "id").unwrap_or_default().to_string();
            res(
                "evs",
                id,
                s(&item, "name"),
                region,
                s(&item, "status"),
                &item,
            )
        })
        .collect())
}

async fn fetch_eip(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    region: &str,
    project_id: &str,
) -> Result<Vec<CloudResource>, PortError> {
    let host = format!("vpc.{region}.myhuaweicloud.com");
    let mut out = Vec::new();
    let eips = huawei_request(
        client,
        "GET",
        &host,
        &format!("/v1/{project_id}/publicips"),
        &[("limit", "1000".to_string())],
        None,
        &[],
        creds,
    )
    .await?;
    for item in array(&eips, "publicips") {
        let id = s(&item, "id").unwrap_or_default().to_string();
        let name = s(&item, "public_ip_address").unwrap_or(&id).to_string();
        out.push(res("eip", id, Some(&name), region, s(&item, "status"), &item));
    }
    let bws = huawei_request(
        client,
        "GET",
        &host,
        &format!("/v1/{project_id}/bandwidths"),
        &[("limit", "1000".to_string())],
        None,
        &[],
        creds,
    )
    .await?;
    for item in array(&bws, "bandwidths") {
        let id = s(&item, "id").unwrap_or_default().to_string();
        out.push(res(
            "bandwidth",
            id,
            s(&item, "name"),
            region,
            s(&item, "status"),
            &item,
        ));
    }
    Ok(out)
}

async fn fetch_vpc_network(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    region: &str,
    project_id: &str,
) -> Result<Vec<CloudResource>, PortError> {
    let host = format!("vpc.{region}.myhuaweicloud.com");
    let mut out = Vec::new();
    let vpcs = huawei_request(
        client,
        "GET",
        &host,
        &format!("/v3/{project_id}/vpc/vpcs"),
        &[("limit", "2000".to_string())],
        None,
        &[],
        creds,
    )
    .await?;
    for item in array(&vpcs, "vpcs") {
        let id = s(&item, "id").unwrap_or_default().to_string();
        out.push(res("vpc", id, s(&item, "name"), region, s(&item, "status"), &item));
    }
    let subnets = huawei_request(
        client,
        "GET",
        &host,
        &format!("/v1/{project_id}/subnets"),
        &[("limit", "2000".to_string())],
        None,
        &[],
        creds,
    )
    .await?;
    for item in array(&subnets, "subnets") {
        let id = s(&item, "id").unwrap_or_default().to_string();
        out.push(res("subnet", id, s(&item, "name"), region, s(&item, "status"), &item));
    }
    let sgs = huawei_request(
        client,
        "GET",
        &host,
        &format!("/v3/{project_id}/vpc/security-groups"),
        &[("limit", "2000".to_string())],
        None,
        &[],
        creds,
    )
    .await?;
    for item in array(&sgs, "security_groups") {
        let id = s(&item, "id").unwrap_or_default().to_string();
        out.push(res("security_group", id, s(&item, "name"), region, None, &item));
    }
    Ok(out)
}

async fn fetch_hss(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    region: &str,
    project_id: &str,
) -> Result<Vec<CloudResource>, PortError> {
    let host = format!("hss.{region}.myhuaweicloud.com");
    let mut out = Vec::new();
    let mut offset = 0u64;
    loop {
        let json = huawei_request(
            client,
            "GET",
            &host,
            &format!("/v5/{project_id}/host-management/hosts"),
            &[
                ("enterprise_project_id", "all_granted_eps".to_string()),
                ("limit", "200".to_string()),
                ("offset", offset.to_string()),
            ],
            None,
            &[("content-type", "application/json")],
            creds,
        )
        .await?;
        let list = array(&json, "data_list");
        let n = list.len();
        for item in list {
            let id = s(&item, "host_id")
                .or_else(|| s(&item, "resource_id"))
                .unwrap_or_default()
                .to_string();
            out.push(res(
                "hss_host",
                id,
                s(&item, "host_name"),
                region,
                s(&item, "agent_status"),
                &item,
            ));
        }
        let total = json.get("total_num").and_then(|v| v.as_u64()).unwrap_or(out.len() as u64);
        offset += n as u64;
        if n < 200 || offset >= total {
            break;
        }
    }
    Ok(out)
}

async fn fetch_dms_rocketmq(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    region: &str,
    project_id: &str,
) -> Result<Vec<CloudResource>, PortError> {
    let host = format!("dms.{region}.myhuaweicloud.com");
    let mut out = Vec::new();
    let mut offset = 0u64;
    loop {
        let json = huawei_request(
            client,
            "GET",
            &host,
            &format!("/v2/{project_id}/instances"),
            &[
                ("engine", "rocketmq".to_string()),
                ("limit", "50".to_string()),
                ("offset", offset.to_string()),
            ],
            None,
            &[],
            creds,
        )
        .await?;
        let list = array(&json, "instances");
        let n = list.len();
        for item in list {
            let id = s(&item, "instance_id").unwrap_or_default().to_string();
            out.push(res(
                "rocketmq",
                id,
                s(&item, "name"),
                region,
                s(&item, "status"),
                &item,
            ));
        }
        let total = json.get("instance_num").and_then(|v| v.as_u64()).unwrap_or(out.len() as u64);
        offset += n as u64;
        if n < 50 || offset >= total {
            break;
        }
    }
    Ok(out)
}

async fn fetch_smn(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    region: &str,
    project_id: &str,
) -> Result<Vec<CloudResource>, PortError> {
    let host = format!("smn.{region}.myhuaweicloud.com");
    let mut out = Vec::new();
    let mut offset = 0u64;
    loop {
        let json = huawei_request(
            client,
            "GET",
            &host,
            &format!("/v2/{project_id}/notifications/topics"),
            &[
                ("limit", "100".to_string()),
                ("offset", offset.to_string()),
            ],
            None,
            &[],
            creds,
        )
        .await?;
        let list = array(&json, "topics");
        let n = list.len();
        for item in list {
            let id = s(&item, "topic_id")
                .or_else(|| s(&item, "topic_urn"))
                .unwrap_or_default()
                .to_string();
            out.push(res("smn_topic", id, s(&item, "name"), region, None, &item));
        }
        let total = json.get("topic_count").and_then(|v| v.as_u64()).unwrap_or(out.len() as u64);
        offset += n as u64;
        if n < 100 || offset >= total {
            break;
        }
    }
    Ok(out)
}

async fn fetch_rds(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    region: &str,
    project_id: &str,
) -> Result<Vec<CloudResource>, PortError> {
    let host = format!("rds.{region}.myhuaweicloud.com");
    let mut out = Vec::new();
    let mut offset = 0u64;
    loop {
        let json = huawei_request(
            client,
            "GET",
            &host,
            &format!("/v3/{project_id}/instances"),
            &[
                ("limit", "100".to_string()),
                ("offset", offset.to_string()),
            ],
            None,
            &[],
            creds,
        )
        .await?;
        let list = array(&json, "instances");
        let n = list.len();
        for item in list {
            let id = s(&item, "id").unwrap_or_default().to_string();
            out.push(res("rds", id, s(&item, "name"), region, s(&item, "status"), &item));
        }
        let total = json.get("total_count").and_then(|v| v.as_u64()).unwrap_or(out.len() as u64);
        offset += n as u64;
        if n < 100 || offset >= total {
            break;
        }
    }
    Ok(out)
}

async fn fetch_elb(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    region: &str,
    project_id: &str,
) -> Result<Vec<CloudResource>, PortError> {
    let host = format!("elb.{region}.myhuaweicloud.com");
    let mut out = Vec::new();
    let lbs = huawei_request(
        client,
        "GET",
        &host,
        &format!("/v3/{project_id}/elb/loadbalancers"),
        &[("limit", "2000".to_string())],
        None,
        &[],
        creds,
    )
    .await?;
    for item in array(&lbs, "loadbalancers") {
        let id = s(&item, "id").unwrap_or_default().to_string();
        out.push(res(
            "elb",
            id,
            s(&item, "name"),
            region,
            s(&item, "operating_status").or_else(|| s(&item, "provisioning_status")),
            &item,
        ));
    }
    let listeners = huawei_request(
        client,
        "GET",
        &host,
        &format!("/v3/{project_id}/elb/listeners"),
        &[("limit", "2000".to_string())],
        None,
        &[],
        creds,
    )
    .await?;
    for item in array(&listeners, "listeners") {
        let id = s(&item, "id").unwrap_or_default().to_string();
        out.push(res(
            "listener",
            id,
            s(&item, "name"),
            region,
            Some("ACTIVE"),
            &item,
        ));
    }
    // Pools + backend members enrich ELB data so the architecture graph can
    // draw ELB → ECS backend connections.
    let mut pools_by_lb: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    if let Ok(pools_json) = huawei_request(
        client,
        "GET",
        &host,
        &format!("/v3/{project_id}/elb/pools"),
        &[("limit", "2000".to_string())],
        None,
        &[],
        creds,
    )
    .await
    {
        for pool in array(&pools_json, "pools") {
            let pool_id = s(&pool, "id").unwrap_or_default().to_string();
            if pool_id.is_empty() {
                continue;
            }
            let members = match huawei_request(
                client,
                "GET",
                &host,
                &format!("/v3/{project_id}/elb/pools/{pool_id}/members"),
                &[("limit", "1000".to_string())],
                None,
                &[],
                creds,
            )
            .await
            {
                Ok(json) => array(&json, "members"),
                Err(_) => Vec::new(),
            };
            let listener_ids: Vec<String> = array(&pool, "listeners")
                .iter()
                .filter_map(|item| s(item, "id").map(str::to_string))
                .collect();
            let entry = json!({
                "id": pool_id,
                "name": s(&pool, "name"),
                "protocol": s(&pool, "protocol"),
                "listener_ids": listener_ids,
                "members": members,
            });
            for lb in array(&pool, "loadbalancers") {
                if let Some(lb_id) = s(&lb, "id") {
                    pools_by_lb
                        .entry(lb_id.to_string())
                        .or_default()
                        .push(entry.clone());
                }
            }
        }
    }
    for resource in &mut out {
        if resource.resource_type == "elb" {
            if let Some(pools) = pools_by_lb.remove(&resource.resource_id) {
                if let Some(obj) = resource.data.as_object_mut() {
                    obj.insert("pools".into(), Value::Array(pools));
                }
            }
        }
    }
    Ok(out)
}

async fn fetch_dcs(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    region: &str,
    project_id: &str,
) -> Result<Vec<CloudResource>, PortError> {
    let host = format!("dcs.{region}.myhuaweicloud.com");
    let mut out = Vec::new();
    let json = huawei_request(
        client,
        "GET",
        &host,
        &format!("/v2/{project_id}/instances"),
        &[
            ("limit", "1000".to_string()),
            ("offset", "0".to_string()),
        ],
        None,
        &[],
        creds,
    )
    .await?;
    let mut node_counts: BTreeMap<String, u64> = BTreeMap::new();
    let nodes_json = huawei_request(
        client,
        "GET",
        &host,
        &format!("/v2/{project_id}/instances-logical-nodes"),
        &[
            ("limit", "100".to_string()),
            ("offset", "0".to_string()),
        ],
        None,
        &[],
        creds,
    )
    .await?;
    let mut node_resources = Vec::new();
    for inst in array(&nodes_json, "instances") {
        let iid = s(&inst, "instance_id").unwrap_or_default().to_string();
        let count = inst.get("node_count").and_then(|v| v.as_u64()).unwrap_or(0);
        node_counts.insert(iid.clone(), count);
        for (idx, node) in array(&inst, "nodes").into_iter().enumerate() {
            let node_id = s(&node, "node_id")
                .or_else(|| s(&node, "logical_node_id"))
                .map(str::to_string)
                .unwrap_or_else(|| format!("{iid}-{idx}"));
            let mut data = node.clone();
            if let Some(obj) = data.as_object_mut() {
                obj.insert("instance_id".to_string(), Value::String(iid.clone()));
            }
            node_resources.push(res(
                "dcs_node",
                format!("{iid}:{node_id}"),
                s(&node, "name").or_else(|| s(&node, "node_ip")),
                region,
                s(&node, "status"),
                &data,
            ));
        }
    }
    for item in array(&json, "instances") {
        let id = s(&item, "instance_id").unwrap_or_default().to_string();
        let mut data = item.clone();
        if let Some(obj) = data.as_object_mut() {
            if let Some(count) = node_counts.get(&id) {
                obj.insert("node_count".to_string(), json!(count));
            }
        }
        out.push(res(
            "dcs",
            id,
            s(&item, "name"),
            region,
            s(&item, "status"),
            &data,
        ));
    }
    out.extend(node_resources);
    Ok(out)
}

async fn fetch_kms(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    region: &str,
    project_id: &str,
) -> Result<Vec<CloudResource>, PortError> {
    let host = format!("kms.{region}.myhuaweicloud.com");
    let mut out = Vec::new();
    let mut marker = String::new();
    loop {
        let body = if marker.is_empty() {
            json!({"limit": "100"}).to_string()
        } else {
            json!({"limit": "100", "marker": marker}).to_string()
        };
        let json = huawei_request(
            client,
            "POST",
            &host,
            &format!("/v1.0/{project_id}/kms/list-keys"),
            &[],
            Some(&body),
            &[],
            creds,
        )
        .await?;
        let details = array(&json, "key_details");
        for item in details {
            let id = s(&item, "key_id").unwrap_or_default().to_string();
            out.push(res(
                "kms_key",
                id,
                s(&item, "key_alias"),
                region,
                s(&item, "key_state"),
                &item,
            ));
        }
        let truncated = json.get("truncated").and_then(|v| v.as_bool()).unwrap_or(false);
        if !truncated {
            break;
        }
        marker = json
            .get("next_marker")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if marker.is_empty() {
            break;
        }
    }
    Ok(out)
}

async fn fetch_keypairs(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    region: &str,
    project_id: &str,
) -> Result<Vec<CloudResource>, PortError> {
    let host = format!("kms.{region}.myhuaweicloud.com");
    let json = huawei_request(
        client,
        "GET",
        &host,
        &format!("/v3/{project_id}/keypairs"),
        &[("limit", "1000".to_string())],
        None,
        &[],
        creds,
    )
    .await?;
    let mut out = Vec::new();
    for wrapper in array(&json, "keypairs") {
        let item = wrapper.get("keypair").cloned().unwrap_or(wrapper);
        let name = s(&item, "name").unwrap_or_default().to_string();
        out.push(res("keypair", name, s(&item, "name"), region, None, &item));
    }
    Ok(out)
}

async fn fetch_certificates(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    region: &str,
) -> Result<Vec<CloudResource>, PortError> {
    let host = format!("scm.{region}.myhuaweicloud.com");
    let json = huawei_request(
        client,
        "GET",
        &host,
        "/v3/scm/certificates",
        &[
            ("limit", "50".to_string()),
            ("offset", "0".to_string()),
        ],
        None,
        &[],
        creds,
    )
    .await?;
    Ok(array(&json, "certificates")
        .into_iter()
        .map(|item| {
            let id = s(&item, "id").unwrap_or_default().to_string();
            res(
                "certificate",
                id,
                s(&item, "name").or_else(|| s(&item, "domain")),
                region,
                s(&item, "status"),
                &item,
            )
        })
        .collect())
}

async fn fetch_obs_buckets(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    region: &str,
) -> Result<Vec<CloudResource>, PortError> {
    let host = format!("obs.{region}.myhuaweicloud.com");
    let date = Utc::now().format("%a, %d %b %Y %H:%M:%S GMT").to_string();
    let string_to_sign = format!("GET\n\n\n{date}\n/");
    let sig = base64_encode(&hmac_sha1(
        creds.secret_access_key.as_bytes(),
        string_to_sign.as_bytes(),
    ));
    let url = format!("https://{host}/");
    let response = client
        .get(&url)
        .header("Date", &date)
        .header(
            "Authorization",
            format!("OBS {}:{sig}", creds.access_key_id),
        )
        .send()
        .await
        .map_err(|e| PortError::Cloud(format!("huawei OBS request failed ({url}): {e}")))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|e| PortError::Cloud(format!("huawei OBS read body failed ({url}): {e}")))?;
    if !status.is_success() {
        return Err(PortError::Cloud(format!(
            "huawei OBS HTTP {status} ({url}): {}",
            truncate(&text, 300)
        )));
    }
    let mut out = Vec::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find("<Bucket>") {
        let after = &rest[start + "<Bucket>".len()..];
        let Some(end) = after.find("</Bucket>") else { break };
        let block = &after[..end];
        let extract = |tag: &str| -> Option<String> {
            let open = format!("<{tag}>");
            let close = format!("</{tag}>");
            let s0 = block.find(&open)? + open.len();
            let e0 = block[s0..].find(&close)? + s0;
            Some(block[s0..e0].to_string())
        };
        if let Some(name) = extract("Name") {
            let location = extract("Location").unwrap_or_else(|| region.to_string());
            let data = json!({
                "name": name,
                "creation_date": extract("CreationDate"),
                "location": location,
                "bucket_type": extract("BucketType"),
            });
            out.push(res(
                "obs_bucket",
                name.clone(),
                Some(&name),
                &location,
                None,
                &data,
            ));
        }
        rest = &after[end + "</Bucket>".len()..];
    }
    Ok(out)
}

const CES_METRICS: [(&str, &str); 8] = [
    ("SYS.ECS", "cpu_util"),
    ("AGT.ECS", "mem_usedPercent"),
    ("SYS.ECS", "mem_util"),
    ("SYS.ECS", "network_vm_connections"),
    ("SYS.ECS", "disk_read_bytes_rate"),
    ("SYS.ECS", "disk_write_bytes_rate"),
    ("SYS.ECS", "network_incoming_bytes_aggregate_rate"),
    ("SYS.ECS", "network_outgoing_bytes_aggregate_rate"),
];

/// Parse a Cloud Eye `batch-query-metric-data` response into per-instance
/// metrics, taking the latest datapoint of each series.
pub fn parse_ces_metrics(json: &Value) -> BTreeMap<String, CloudInstanceMetrics> {
    let now = Utc::now();
    let mut map: BTreeMap<String, CloudInstanceMetrics> = BTreeMap::new();
    for item in array(json, "metrics") {
        let namespace = item["namespace"].as_str().unwrap_or("");
        let metric_name = item["metric_name"].as_str().unwrap_or("");
        let instance_id = item["dimensions"]
            .as_array()
            .and_then(|items| items.first())
            .and_then(|d| d["value"].as_str())
            .unwrap_or("");
        if instance_id.is_empty() {
            continue;
        }
        let value = item["datapoints"]
            .as_array()
            .and_then(|points| points.last())
            .and_then(|point| {
                point["average"]
                    .as_f64()
                    .or_else(|| point["sum"].as_f64())
                    .or_else(|| point["max"].as_f64())
            });
        let entry = map
            .entry(instance_id.to_string())
            .or_insert_with(|| CloudInstanceMetrics {
                provider: "huawei".to_string(),
                account_id: String::new(),
                instance_id: instance_id.to_string(),
                cpu_percent: None,
                memory_percent: None,
                connections: None,
                disk_read_bps: None,
                disk_write_bps: None,
                net_rx_bps: None,
                net_tx_bps: None,
                collected_at: now,
            });
        let Some(value) = value else { continue };
        match (namespace, metric_name) {
            ("SYS.ECS", "cpu_util") => entry.cpu_percent = Some(value),
            ("AGT.ECS", "mem_usedPercent") => entry.memory_percent = Some(value),
            ("SYS.ECS", "mem_util") => {
                if entry.memory_percent.is_none() {
                    entry.memory_percent = Some(value);
                }
            }
            ("SYS.ECS", "network_vm_connections") => {
                entry.connections = Some(value.max(0.0).round() as u64)
            }
            ("SYS.ECS", "disk_read_bytes_rate") => entry.disk_read_bps = Some(value),
            ("SYS.ECS", "disk_write_bytes_rate") => entry.disk_write_bps = Some(value),
            ("SYS.ECS", "network_incoming_bytes_aggregate_rate") => {
                entry.net_rx_bps = Some(value)
            }
            ("SYS.ECS", "network_outgoing_bytes_aggregate_rate") => {
                entry.net_tx_bps = Some(value)
            }
            _ => {}
        }
    }
    map
}

async fn project_id_for_region(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    region: &str,
) -> Result<String, PortError> {
    let json = huawei_get(
        client,
        "iam.myhuaweicloud.com",
        "/v3/projects",
        &[("name", region.to_string())],
        creds,
    )
    .await?;
    let projects = json["projects"].as_array().cloned().unwrap_or_default();
    projects
        .iter()
        .find(|p| p["name"].as_str() == Some(region))
        .or_else(|| projects.first())
        .and_then(|p| p["id"].as_str())
        .map(str::to_string)
        .ok_or_else(|| {
            PortError::Cloud(format!(
                "huawei: cannot resolve project id for region {region}"
            ))
        })
}

#[async_trait]
impl CloudProvider for HuaweiCloud {
    fn provider(&self) -> &'static str {
        "huawei"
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
            let project_id = project_id_for_region(&self.client, creds, &region).await?;
            let host = format!("ecs.{region}.myhuaweicloud.com");
            // ECS v1 native API: /v1/{project_id}/cloudservers/detail.
            // (`/v1/{project_id}/servers/detail` does not exist on the gateway;
            // OpenStack-compatible `/servers/detail` is only under /v2.1/.)
            let path = ecs_servers_detail_path(&project_id);
            let mut page = 1u64;
            let mut pages = 0u64;
            loop {
                let json = huawei_get(
                    &self.client,
                    &host,
                    &path,
                    &[
                        ("limit", PAGE_SIZE.to_string()),
                        // This API's offset is a page number (0/1 = first page).
                        ("offset", page.to_string()),
                    ],
                    creds,
                )
                .await?;
                let mut batch = parse_servers_response(&json, &region);
                let count = batch.len();
                out.append(&mut batch);
                pages += 1;
                if count < PAGE_SIZE as usize || pages >= MAX_PAGES {
                    break;
                }
                page += 1;
            }
        }
        Ok(out)
    }

    async fn list_resources(
        &self,
        creds: &CloudCredentials,
        regions: &[String],
    ) -> Result<Vec<CloudResource>, PortError> {
        let regions: Vec<String> = if regions.is_empty() {
            DEFAULT_REGIONS.iter().map(|s| s.to_string()).collect()
        } else {
            regions.to_vec()
        };
        let mut out: Vec<CloudResource> = Vec::new();
        for region in &regions {
            let project_id = match project_id_for_region(&self.client, creds, region).await {
                Ok(id) => id,
                Err(_) => continue,
            };
            for part in [
                fetch_evs(&self.client, creds, region, &project_id).await,
                fetch_eip(&self.client, creds, region, &project_id).await,
                fetch_vpc_network(&self.client, creds, region, &project_id).await,
                fetch_hss(&self.client, creds, region, &project_id).await,
                fetch_dms_rocketmq(&self.client, creds, region, &project_id).await,
                fetch_smn(&self.client, creds, region, &project_id).await,
                fetch_rds(&self.client, creds, region, &project_id).await,
                fetch_elb(&self.client, creds, region, &project_id).await,
                fetch_dcs(&self.client, creds, region, &project_id).await,
                fetch_kms(&self.client, creds, region, &project_id).await,
                fetch_keypairs(&self.client, creds, region, &project_id).await,
            ] {
                if let Ok(mut list) = part {
                    out.append(&mut list);
                }
            }
        }
        // Global / account-scoped services: fetch once via the first region endpoint.
        if let Some(region) = regions.first() {
            if let Ok(mut certs) = fetch_certificates(&self.client, creds, region).await {
                out.append(&mut certs);
            }
            if let Ok(mut buckets) = fetch_obs_buckets(&self.client, creds, region).await {
                out.append(&mut buckets);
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
        let project_id = project_id_for_region(&self.client, creds, region).await?;
        let host = format!("ecs.{region}.myhuaweicloud.com");
        huawei_get(
            &self.client,
            &host,
            &ecs_servers_detail_path(&project_id),
            &[("limit", "1".to_string()), ("offset", "1".to_string())],
            creds,
        )
        .await?;
        Ok(format!(
            "连接成功：华为云鉴权通过，{region} 可访问 ECS API"
        ))
    }

    async fn get_instance_metrics(
        &self,
        creds: &CloudCredentials,
        _regions: &[String],
        instances: &[CloudInstance],
    ) -> Result<Vec<CloudInstanceMetrics>, PortError> {
        let mut by_region: BTreeMap<String, Vec<&CloudInstance>> = BTreeMap::new();
        for instance in instances {
            if !instance.provider.is_empty() && instance.provider != "huawei" {
                continue;
            }
            by_region
                .entry(instance.region.clone())
                .or_default()
                .push(instance);
        }
        if by_region.is_empty() {
            return Ok(Vec::new());
        }
        let now_ms = Utc::now().timestamp_millis();
        let from_ms = now_ms - 3_600_000;
        let mut out = Vec::new();
        for (region, list) in by_region {
            let project_id = project_id_for_region(&self.client, creds, &region).await?;
            let host = format!("ces.{region}.myhuaweicloud.com");
            // Keep each request within the CES 3000-datapoint limit
            // (25 instances * 8 metrics * 12 points = 2400).
            for chunk in list.chunks(25) {
                let metrics: Vec<Value> = chunk
                    .iter()
                    .flat_map(|instance| {
                        CES_METRICS.iter().map(move |(namespace, name)| {
                            json!({
                                "namespace": namespace,
                                "metric_name": name,
                                "dimensions": [{
                                    "name": "instance_id",
                                    "value": instance.instance_id,
                                }],
                            })
                        })
                    })
                    .collect();
                let body = json!({
                    "metrics": metrics,
                    "from": from_ms,
                    "to": now_ms,
                    "period": "300",
                    "filter": "average",
                })
                .to_string();
                let json = huawei_request(
                    &self.client,
                    "POST",
                    &host,
                    &format!("/V1.0/{project_id}/batch-query-metric-data"),
                    &[],
                    Some(&body),
                    &[],
                    creds,
                )
                .await?;
                let mut parsed = parse_ces_metrics(&json);
                for instance in chunk {
                    if let Some(mut sample) = parsed.remove(&instance.instance_id) {
                        sample.provider = "huawei".to_string();
                        sample.account_id = instance.account_id.clone();
                        out.push(sample);
                    }
                }
            }
        }
        Ok(out)
    }

    async fn get_costs(
        &self,
        creds: &CloudCredentials,
        period: &str,
        _region_hint: Option<&str>,
    ) -> Result<CloudCostSummary, PortError> {
        let mut offset = 0u64;
        let mut pages = 0u64;
        let mut by_product: BTreeMap<String, f64> = BTreeMap::new();
        let mut total = 0.0;
        loop {
            let json = huawei_get(
                &self.client,
                "bss.myhuaweicloud.com",
                "/v2/bills/customer-bills/res-fee-records",
                &[
                    ("bill_type", "1".to_string()),
                    ("cycle", period.to_string()),
                    ("limit", PAGE_SIZE.to_string()),
                    ("offset", offset.to_string()),
                ],
                creds,
            )
            .await?;
            let (items, page_total, total_count) = parse_cost_response(&json)?;
            for item in &items {
                *by_product.entry(item.product.clone()).or_insert(0.0) += item.amount;
            }
            total += page_total;
            let raw_count = json["fee_records"]
                .as_array()
                .or_else(|| json["feeRecords"].as_array())
                .map(|a| a.len())
                .unwrap_or(0) as u64;
            pages += 1;
            if raw_count < PAGE_SIZE || offset + raw_count >= total_count || pages >= MAX_PAGES {
                break;
            }
            offset += PAGE_SIZE;
        }
        let by_product = by_product
            .into_iter()
            .map(|(product, amount)| CloudCostItem {
                product,
                amount: round2(amount),
            })
            .collect();
        Ok(CloudCostSummary {
            provider: "huawei".to_string(),
            period: period.to_string(),
            currency: "CNY".to_string(),
            total: round2(total),
            by_product,
            fetched_at: Utc::now(),
        })
    }

    async fn get_account_balance(
        &self,
        creds: &CloudCredentials,
    ) -> Result<CloudBalance, PortError> {
        let json = bss_request(
            &self.client,
            "GET",
            "/v2/accounts/customer-accounts/balances",
            &[],
            None,
            creds,
        )
        .await?;
        Ok(parse_balance_response(&json))
    }

    async fn list_renewal_resources(
        &self,
        creds: &CloudCredentials,
        begin: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> Result<Vec<CloudRenewalItem>, PortError> {
        let mut out: Vec<CloudRenewalItem> = Vec::new();
        let mut offset = 0u64;
        for _page in 0..10 {
            let body = json!({
                "status_list": [2, 5],
                "expire_time_begin": begin.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                "expire_time_end": end.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                "offset": offset,
                "limit": 200,
                "only_main_resource": 0
            });
            let json = match bss_post(
                &self.client,
                "/v2/orders/subscriptions/resources/query",
                &body,
                creds,
            )
            .await
            {
                Ok(json) => json,
                Err(first) => match bss_post(
                    &self.client,
                    "/v2/orders/suscriptions/resources/query",
                    &body,
                    creds,
                )
                .await
                {
                    Ok(json) => json,
                    Err(_) => return Err(first),
                },
            };
            let raw_len = json["data"]
                .as_array()
                .or_else(|| json["resources"].as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            out.extend(parse_renewal_response(&json));
            let total = json["total_count"]
                .as_u64()
                .or_else(|| json["totalCount"].as_u64())
                .unwrap_or(raw_len as u64);
            offset += raw_len as u64;
            if raw_len == 0 || offset >= total || raw_len < 200 {
                break;
            }
        }
        out.sort_by(|a, b| a.expire_time.cmp(&b.expire_time));
        Ok(out)
    }

    async fn get_renewal_prices(
        &self,
        creds: &CloudCredentials,
        resource_ids: &[String],
    ) -> Result<BTreeMap<String, f64>, PortError> {
        let mut prices = BTreeMap::new();
        for chunk in resource_ids.chunks(10) {
            let body = json!({
                "resource_ids": chunk,
                "period_type": 2,
                "period_num": 1,
                "include_relative_resources": false
            });
            let json = bss_post(
                &self.client,
                "/v2/bills/ratings/period-resources/renew-rate",
                &body,
                creds,
            )
            .await?;
            if let Some(results) = json["renew_inquiry_results"].as_array() {
                for item in results {
                    if let (Some(id), Some(amount)) = (
                        str_field_any(item, &["resource_id", "resourceId"]),
                        num_value(&item["amount"]),
                    ) {
                        prices.insert(id.to_string(), round2(amount));
                    }
                }
            }
        }
        Ok(prices)
    }

    async fn get_cost_points(
        &self,
        creds: &CloudCredentials,
        begin: &str,
        end: &str,
        time_measure_id: u32,
        dimension_key: &str,
    ) -> Result<Vec<CloudCostPoint>, PortError> {
        fetch_cost_points(
            &self.client,
            creds,
            begin,
            end,
            time_measure_id,
            dimension_key,
            None,
        )
        .await
    }

    async fn get_cost_points_filtered(
        &self,
        creds: &CloudCredentials,
        begin: &str,
        end: &str,
        time_measure_id: u32,
        dimension_key: &str,
        filter_key: &str,
        filter_values: &[String],
    ) -> Result<Vec<CloudCostPoint>, PortError> {
        fetch_cost_points(
            &self.client,
            creds,
            begin,
            end,
            time_measure_id,
            dimension_key,
            Some((filter_key, filter_values)),
        )
        .await
    }
}

async fn fetch_cost_points(
    client: &reqwest::Client,
    creds: &CloudCredentials,
    begin: &str,
    end: &str,
    time_measure_id: u32,
    dimension_key: &str,
    filter: Option<(&str, &[String])>,
) -> Result<Vec<CloudCostPoint>, PortError> {
    let mut points = Vec::new();
    let mut offset = 0u64;
    for _page in 0..5 {
        let mut body = json!({
            "amount_type": "PAYMENT_AMOUNT",
            "cost_type": "ORIGINAL_COST",
            "time_condition": {
                "begin_time": begin,
                "end_time": end,
                "time_measure_id": time_measure_id
            },
            "groupby": [{"type": "dimension", "key": dimension_key}],
            "offset": offset,
            "limit": 1000
        });
        if let Some((key, values)) = filter {
            body["filters"] = json!([{
                "operator": 0,
                "filter_factor": {"key": key, "value": values}
            }]);
        }
        let json = bss_post(client, "/v4/costs/cost-analysed-bills/query", &body, creds).await?;
        let page_len = json["cost_data"]
            .as_array()
            .or_else(|| json["costData"].as_array())
            .map(|a| a.len())
            .unwrap_or(0);
        points.extend(parse_cost_points_response(&json));
        let total = json["total_count"]
            .as_u64()
            .or_else(|| json["totalCount"].as_u64())
            .unwrap_or(page_len as u64);
        offset += page_len as u64;
        if page_len == 0 || offset >= total || page_len < 1000 {
            break;
        }
    }
    Ok(points)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ecs_servers_detail_path_uses_cloudservers() {
        assert_eq!(
            ecs_servers_detail_path("proj-123"),
            "/v1/proj-123/cloudservers/detail"
        );
        assert!(!ecs_servers_detail_path("proj-123").starts_with("/v1/proj-123/servers/"));
    }

    #[test]
    fn canonical_uri_gets_trailing_slash() {
        assert_eq!(
            ensure_canonical_uri_trailing_slash("/v3/projects"),
            "/v3/projects/"
        );
        assert_eq!(
            ensure_canonical_uri_trailing_slash("/v3/projects/"),
            "/v3/projects/"
        );
        assert_eq!(ensure_canonical_uri_trailing_slash("/"), "/");

        let without_slash = build_canonical_request(
            "GET",
            "/v3/projects",
            "name=cn-north-4",
            "iam.myhuaweicloud.com",
            "20261218T073720Z",
            "",
        );
        let with_slash = build_canonical_request(
            "GET",
            "/v3/projects/",
            "name=cn-north-4",
            "iam.myhuaweicloud.com",
            "20261218T073720Z",
            "",
        );
        assert_eq!(without_slash, with_slash);
        assert_eq!(
            without_slash,
            "GET\n/v3/projects/\nname=cn-north-4\nhost:iam.myhuaweicloud.com\nx-sdk-date:20261218T073720Z\n\nhost;x-sdk-date\ne3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sign_sdk(
                "AKID",
                "SECRET",
                "GET",
                "iam.myhuaweicloud.com",
                "/v3/projects",
                "name=cn-north-4",
                "",
                "20261218T073720Z",
            ),
            sign_sdk(
                "AKID",
                "SECRET",
                "GET",
                "iam.myhuaweicloud.com",
                "/v3/projects/",
                "name=cn-north-4",
                "",
                "20261218T073720Z",
            )
        );
    }

    #[test]
    fn canonical_query_and_signature() {
        let query = canonical_query(&[
            ("offset", "100".into()),
            ("limit", "100".into()),
            ("name", "a b".into()),
        ]);
        assert_eq!(query, "limit=100&name=a%20b&offset=100");
        let auth = sign_sdk(
            "AKID",
            "SECRET",
            "GET",
            "ecs.cn-north-4.myhuaweicloud.com",
            "/v1/project-id/servers/detail",
            "limit=100&offset=0",
            "",
            "20261216T000000Z",
        );
        assert!(auth.starts_with("SDK-HMAC-SHA256 Access=AKID, SignedHeaders=host;x-sdk-date, Signature="));
        let sig = auth.rsplit("Signature=").next().unwrap();
        assert_eq!(sig.len(), 64);
        assert!(sig.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(
            auth,
            sign_sdk(
                "AKID",
                "SECRET",
                "GET",
                "ecs.cn-north-4.myhuaweicloud.com",
                "/v1/project-id/servers/detail",
                "limit=100&offset=0",
                "",
                "20261216T000000Z",
            )
        );
    }

    #[test]
    fn parses_servers_fixture() {
        let json = json!({
            "servers": [{
                "id": "server-1",
                "name": "app-1",
                "status": "ACTIVE",
                "OS-EXT-AZ:availability_zone": "cn-north-4a",
                "flavor": { "name": "s6.large.2" },
                "metadata": { "os_type": "Linux" },
                "addresses": {
                    "vpc": [
                        { "addr": "192.168.0.10", "version": "4", "OS-EXT-IPS:type": "fixed" },
                        { "addr": "124.70.1.2", "version": "4", "OS-EXT-IPS:type": "floating" }
                    ]
                },
                "tags": [{ "key": "env", "value": "prod" }]
            }]
        });
        let parsed = parse_servers_response(&json, "cn-north-4");
        assert_eq!(parsed.len(), 1);
        let inst = &parsed[0];
        assert_eq!(inst.instance_id, "server-1");
        assert_eq!(inst.public_ip.as_deref(), Some("124.70.1.2"));
        assert_eq!(inst.private_ip.as_deref(), Some("192.168.0.10"));
        assert_eq!(inst.zone.as_deref(), Some("cn-north-4a"));
        assert_eq!(inst.instance_type.as_deref(), Some("s6.large.2"));
        assert_eq!(inst.tags.get("env").map(String::as_str), Some("prod"));
    }

    #[test]
    fn parses_cost_fixture() {
        let json = json!({
            "fee_records": [
                { "product_name": "弹性云服务器 ECS", "amount": 100.25 },
                { "product_name": "对象存储服务 OBS", "amount": "20.75" }
            ],
            "total_count": 2
        });
        let (items, total, count) = parse_cost_response(&json).unwrap();
        assert_eq!(count, 2);
        assert_eq!(total, 121.0);
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn parses_ces_metrics_fixture() {
        let json = json!({
            "metrics": [
                {
                    "namespace": "SYS.ECS",
                    "metric_name": "cpu_util",
                    "dimensions": [{ "name": "instance_id", "value": "ecs-1" }],
                    "unit": "%",
                    "datapoints": [
                        { "average": 20.0, "timestamp": 1 },
                        { "average": 33.5, "timestamp": 2 }
                    ]
                },
                {
                    "namespace": "AGT.ECS",
                    "metric_name": "mem_usedPercent",
                    "dimensions": [{ "name": "instance_id", "value": "ecs-1" }],
                    "datapoints": [{ "average": 61.2, "timestamp": 2 }]
                },
                {
                    "namespace": "SYS.ECS",
                    "metric_name": "network_vm_connections",
                    "dimensions": [{ "name": "instance_id", "value": "ecs-1" }],
                    "datapoints": [{ "average": 114.0, "timestamp": 2 }]
                },
                {
                    "namespace": "SYS.ECS",
                    "metric_name": "disk_read_bytes_rate",
                    "dimensions": [{ "name": "instance_id", "value": "ecs-1" }],
                    "datapoints": [{ "average": 1024.0, "timestamp": 2 }]
                },
                {
                    "namespace": "SYS.ECS",
                    "metric_name": "network_outgoing_bytes_aggregate_rate",
                    "dimensions": [{ "name": "instance_id", "value": "ecs-1" }],
                    "datapoints": [{ "average": 2048.0, "timestamp": 2 }]
                },
                {
                    "namespace": "SYS.ECS",
                    "metric_name": "cpu_util",
                    "dimensions": [{ "name": "instance_id", "value": "ecs-2" }],
                    "datapoints": []
                }
            ]
        });
        let parsed = parse_ces_metrics(&json);
        let first = parsed.get("ecs-1").unwrap();
        assert_eq!(first.cpu_percent, Some(33.5));
        assert_eq!(first.memory_percent, Some(61.2));
        assert_eq!(first.connections, Some(114));
        assert_eq!(first.disk_read_bps, Some(1024.0));
        assert_eq!(first.net_tx_bps, Some(2048.0));
        let second = parsed.get("ecs-2").unwrap();
        assert_eq!(second.cpu_percent, None);
    }
}
