//! Cloud finance dashboard: cost spike detection, renewal reminders, balance
//! advice and budget estimation. Aggregates provider billing APIs into one
//! cached overview payload.

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, TimeZone, Utc};
use domain::{
    CloudAccount, CloudBalance, CloudBalanceAdvice, CloudBudgetEstimate, CloudBudgetLine,
    CloudCostItem, CloudCostPoint, CloudCostSpike, CloudDailyCost, CloudFinanceOverview,
    CloudMonthlyCost, CloudRenewalItem, CloudResourceSpend,
};
use ports::CloudCredentials;

use crate::{App, AppError};

fn bj_offset() -> FixedOffset {
    FixedOffset::east_opt(8 * 3600).expect("valid utc+8 offset")
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn parse_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}

fn parse_utc(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

fn next_month(year: i32, month: u32) -> (i32, u32) {
    if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    }
}

/// Huawei cost analysis returns service type codes (e.g. `hws.service.type.ec2`);
/// map the common ones to human friendly product names.
pub(crate) fn product_label(raw: &str) -> String {
    let code = raw.strip_prefix("hws.service.type.").unwrap_or(raw);
    match code {
        "ec2" => "弹性云服务器 ECS".to_string(),
        "ebs" | "evs" => "云硬盘 EVS".to_string(),
        "dms" => "分布式消息服务 DMS".to_string(),
        "rds" => "云数据库 RDS".to_string(),
        "dcs" => "分布式缓存 DCS/Redis".to_string(),
        "ccm" | "scm" => "SSL 证书".to_string(),
        "vpc" => "虚拟私有云 VPC".to_string(),
        "elb" => "弹性负载均衡 ELB".to_string(),
        "obs" => "对象存储 OBS".to_string(),
        "lts" => "云日志服务 LTS".to_string(),
        "kms" => "数据加密 KMS".to_string(),
        "smn" => "消息通知 SMN".to_string(),
        "aom" => "应用运维管理 AOM".to_string(),
        "devcloud" => "软件开发生产线 CodeArts".to_string(),
        "hss" => "企业主机安全 HSS".to_string(),
        "nat" => "NAT 网关".to_string(),
        "vpn" => "VPN".to_string(),
        "cbr" => "云备份 CBR".to_string(),
        "sfs" => "弹性文件服务 SFS".to_string(),
        "cdn" => "内容分发网络 CDN".to_string(),
        other => other.to_string(),
    }
}

/// Resource cost dimension values look like
/// `hws.service.type.ec2:hws.resource.type.vm:<resource_id>:<resource_name>`.
/// Returns (resource_id, resource_name, service_code).
fn parse_resource_dimension(raw: &str) -> (String, Option<String>, Option<String>) {
    let parts: Vec<&str> = raw.split(':').collect();
    if parts.len() >= 4 && parts[0].starts_with("hws.") {
        let name = parts[3..].join(":");
        (
            parts[2].to_string(),
            Some(name),
            Some(parts[0].to_string()),
        )
    } else {
        (raw.to_string(), None, None)
    }
}

/// Daily totals (finalized days before `today`) and stats for the latest day.
struct DailyStats {
    daily_total: Vec<CloudDailyCost>,
    last_date: Option<String>,
    last_total: Option<f64>,
    avg7: f64,
    /// Median of the 7 days before the latest day (robust run-rate).
    median7: f64,
}

fn build_daily_stats(points: &[CloudCostPoint], today: &str) -> DailyStats {
    let mut totals: BTreeMap<String, f64> = BTreeMap::new();
    for p in points {
        if p.date.as_str() < today {
            *totals.entry(p.date.clone()).or_default() += p.amount;
        }
    }
    let daily_total: Vec<CloudDailyCost> = totals
        .iter()
        .map(|(date, amount)| CloudDailyCost {
            date: date.clone(),
            amount: round2(*amount),
        })
        .collect();
    let last_date = totals.keys().next_back().cloned();
    let last_total = last_date
        .as_ref()
        .and_then(|d| totals.get(d).copied())
        .map(round2);
    let mut avg7 = 0.0;
    let mut median7 = 0.0;
    if let Some(last) = last_date.as_ref().and_then(|d| parse_date(d)) {
        let mut prev7 = Vec::with_capacity(7);
        for back in 1..=7 {
            let date = (last - Duration::days(back)).format("%Y-%m-%d").to_string();
            prev7.push(totals.get(&date).copied().unwrap_or(0.0));
        }
        avg7 = prev7.iter().sum::<f64>() / 7.0;
        let mut sorted = prev7.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        median7 = sorted[3];
        if median7 == 0.0 && avg7 > 0.0 {
            median7 = avg7;
        }
    }
    DailyStats {
        daily_total,
        last_date,
        last_total,
        avg7,
        median7,
    }
}

const ONDEMAND_SURGE_RATIO: f64 = 1.5;
const ONDEMAND_SURGE_MIN_DELTA: f64 = 10.0;
const ONDEMAND_NEW_MIN_AMOUNT: f64 = 1.0;

fn build_product_daily(
    points: &[CloudCostPoint],
    today: &str,
) -> BTreeMap<String, BTreeMap<String, f64>> {
    let mut by_product: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    for p in points {
        if p.date.as_str() < today {
            *by_product
                .entry(p.dimension.clone())
                .or_default()
                .entry(p.date.clone())
                .or_default() += p.amount;
        }
    }
    by_product
}

/// Pay-as-you-go alerts for the latest finalized day (`last_date`).
/// Points passed in must already be filtered to on-demand charging mode.
///  - `new`: product had no on-demand cost in the prior 30-day window and
///    today's amount >= ¥1.
///  - `surge`: existing on-demand product with today's amount >= 1.5x its
///    previous-7-day average AND an increase of at least ¥10 (or no cost in
///    the last 7 days but >= ¥10 today).
fn detect_ondemand_alerts(
    points: &[CloudCostPoint],
    today: &str,
    last_date: &str,
) -> Vec<CloudCostSpike> {
    let Some(last) = parse_date(last_date) else {
        return Vec::new();
    };
    let by_product = build_product_daily(points, today);
    let mut spikes = Vec::new();
    for (product, map) in &by_product {
        let amount = map.get(last_date).copied().unwrap_or(0.0);
        if amount <= 0.0 {
            continue;
        }
        let prior_total: f64 = map
            .iter()
            .filter(|(d, _)| d.as_str() != last_date)
            .map(|(_, v)| *v)
            .sum();
        let mut base_sum = 0.0;
        for back in 1..=7 {
            let prev = (last - Duration::days(back)).format("%Y-%m-%d").to_string();
            base_sum += map.get(&prev).copied().unwrap_or(0.0);
        }
        let baseline = base_sum / 7.0;
        let delta = amount - baseline;
        let ratio = if baseline > 0.001 {
            amount / baseline
        } else {
            0.0
        };
        let (kind, severity) = if prior_total <= 0.001 {
            if amount < ONDEMAND_NEW_MIN_AMOUNT {
                continue;
            }
            (
                "new",
                if amount >= 100.0 { "high" } else { "medium" },
            )
        } else if baseline > 0.001 {
            if amount >= baseline * ONDEMAND_SURGE_RATIO && delta >= ONDEMAND_SURGE_MIN_DELTA {
                (
                    "surge",
                    if ratio >= 2.0 || delta >= 100.0 {
                        "high"
                    } else {
                        "medium"
                    },
                )
            } else {
                continue;
            }
        } else if amount >= ONDEMAND_SURGE_MIN_DELTA {
            // Used earlier in the 30-day window but not in the prior 7 days.
            (
                "surge",
                if amount >= 100.0 { "high" } else { "medium" },
            )
        } else {
            continue;
        };
        let history: Vec<CloudDailyCost> = (0..14)
            .rev()
            .map(|back| {
                let d = (last - Duration::days(back)).format("%Y-%m-%d").to_string();
                CloudDailyCost {
                    amount: round2(map.get(&d).copied().unwrap_or(0.0)),
                    date: d,
                }
            })
            .collect();
        spikes.push(CloudCostSpike {
            kind: kind.to_string(),
            product: product_label(product),
            date: last_date.to_string(),
            amount: round2(amount),
            baseline: round2(baseline),
            delta: round2(delta),
            ratio: round2(ratio),
            severity: severity.to_string(),
            history,
        });
    }
    spikes.sort_by(|a, b| {
        b.delta
            .partial_cmp(&a.delta)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    spikes
}

fn build_monthly(points: &[CloudCostPoint]) -> Vec<CloudMonthlyCost> {
    let mut map: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    for p in points {
        *map.entry(p.date.clone())
            .or_default()
            .entry(product_label(&p.dimension))
            .or_default() += p.amount;
    }
    map.into_iter()
        .map(|(period, products)| {
            let total: f64 = products.values().sum();
            let mut by_product: Vec<CloudCostItem> = products
                .into_iter()
                .map(|(product, amount)| CloudCostItem {
                    product,
                    amount: round2(amount),
                })
                .collect();
            by_product.sort_by(|a, b| {
                b.amount
                    .partial_cmp(&a.amount)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            CloudMonthlyCost {
                period,
                total: round2(total),
                by_product,
            }
        })
        .collect()
}

fn build_budgets(
    monthly: &[CloudMonthlyCost],
    renewals: &[CloudRenewalItem],
    today: NaiveDate,
    currency: &str,
) -> (Option<CloudBudgetEstimate>, Option<CloudBudgetEstimate>) {
    let current_period = today.format("%Y-%m").to_string();
    let complete: Vec<&CloudMonthlyCost> = monthly
        .iter()
        .filter(|m| m.period.as_str() < current_period.as_str() && m.total > 0.0)
        .collect();
    let recent: Vec<&CloudMonthlyCost> = complete[complete.len().saturating_sub(6)..].to_vec();
    let recent_sum: f64 = recent.iter().map(|m| m.total).sum();
    // Trim the highest and lowest month when there are at least 3 months, so a
    // one-off annual prepayment does not dominate the recurring baseline.
    let (base, base_note) = if recent.len() >= 3 {
        let mut totals: Vec<f64> = recent.iter().map(|m| m.total).collect();
        totals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let trimmed = &totals[1..totals.len() - 1];
        let avg = trimmed.iter().sum::<f64>() / trimmed.len() as f64;
        (
            avg,
            format!(
                "近 {} 个完整月（{} ~ {}）合计 ¥{:.2}，剔除最高/最低后月均 ¥{:.2}",
                recent.len(),
                recent.first().map(|m| m.period.as_str()).unwrap_or("-"),
                recent.last().map(|m| m.period.as_str()).unwrap_or("-"),
                round2(recent_sum),
                round2(avg)
            ),
        )
    } else if !recent.is_empty() {
        let avg = recent_sum / recent.len() as f64;
        (
            avg,
            format!(
                "近 {} 个完整月（{}）月均 ¥{:.2}",
                recent.len(),
                recent
                    .iter()
                    .map(|m| m.period.as_str())
                    .collect::<Vec<_>>()
                    .join("、"),
                round2(avg)
            ),
        )
    } else {
        (0.0, "暂无完整月历史数据，日常消耗按 0 估算".to_string())
    };
    let _ = recent_sum;

    // Renewals falling due next calendar month (Beijing time).
    let (nm_year, nm_month) = next_month(today.year(), today.month());
    let (nnm_year, nnm_month) = next_month(nm_year, nm_month);
    let nm_start = bj_offset()
        .with_ymd_and_hms(nm_year, nm_month, 1, 0, 0, 0)
        .single()
        .map(|d| d.with_timezone(&Utc));
    let nm_end = bj_offset()
        .with_ymd_and_hms(nnm_year, nnm_month, 1, 0, 0, 0)
        .single()
        .map(|d| d.with_timezone(&Utc));
    let mut next_month_renewal = 0.0;
    let mut nm_count = 0usize;
    let mut nm_priced = 0usize;
    if let (Some(start), Some(end)) = (nm_start, nm_end) {
        for r in renewals.iter().filter(|r| r.is_main && r.days_left >= 0) {
            let Some(exp) = parse_utc(&r.expire_time) else {
                continue;
            };
            if exp >= start && exp < end {
                nm_count += 1;
                if let Some(price) = r.price {
                    next_month_renewal += price;
                    nm_priced += 1;
                }
            }
        }
    }

    let base_next = round2(base);
    let buffer = (base_next + next_month_renewal) * 0.10;
    let renewal_note = if nm_count == 0 {
        "次月无包周期主资源到期".to_string()
    } else if nm_priced < nm_count {
        format!(
            "次月到期包周期主资源 {} 个，已取得续费询价 {} 个（其余未计入）",
            nm_count, nm_priced
        )
    } else {
        format!("次月到期包周期主资源 {} 个，均按续费一个月询价", nm_count)
    };
    let next_month_total = round2(base_next + next_month_renewal + buffer);
    let next_month = Some(CloudBudgetEstimate {
        lines: vec![
            CloudBudgetLine {
                label: "日常月消耗预估".to_string(),
                amount: base_next,
                note: base_note,
            },
            CloudBudgetLine {
                label: "次月到期续费预估".to_string(),
                amount: round2(next_month_renewal),
                note: renewal_note,
            },
            CloudBudgetLine {
                label: "预算缓冲（10%）".to_string(),
                amount: round2(buffer),
                note: "按前两项合计预留 10% 浮动".to_string(),
            },
        ],
        total: next_month_total,
        note: format!(
            "预计周期 {}（{currency}），按成本中心数据估算，仅供参考",
            nm_year_month_label(nm_year, nm_month)
        ),
    });

    // Next-year budget: trailing 12 months of actual cost (current month uses
    // actual amount so far when available).
    let trailing: Vec<&CloudMonthlyCost> = monthly
        .iter()
        .filter(|m| m.total > 0.0)
        .collect();
    let trailing12: Vec<&CloudMonthlyCost> = trailing[trailing.len().saturating_sub(12)..].to_vec();
    let year_est = if trailing12.is_empty() {
        None
    } else if trailing12.len() >= 12 {
        let sum: f64 = trailing12.iter().map(|m| m.total).sum();
        Some((
            sum,
            format!(
                "近 12 个月实际成本合计（{} ~ {}，含本月至今）",
                trailing12.first().map(|m| m.period.as_str()).unwrap_or("-"),
                trailing12.last().map(|m| m.period.as_str()).unwrap_or("-")
            ),
        ))
    } else {
        let sum: f64 = trailing12.iter().map(|m| m.total).sum();
        let avg = sum / trailing12.len() as f64;
        Some((
            avg * 12.0,
            format!(
                "近 {} 个月月均 ¥{:.2} × 12（含本月至今）",
                trailing12.len(),
                round2(avg)
            ),
        ))
    };
    let next_year = year_est.map(|(base, note)| {
        let buffer = base * 0.10;
        CloudBudgetEstimate {
            lines: vec![
                CloudBudgetLine {
                    label: "年度基准消耗".to_string(),
                    amount: round2(base),
                    note,
                },
                CloudBudgetLine {
                    label: "预算缓冲（10%）".to_string(),
                    amount: round2(buffer),
                    note: "按年度基准预留 10% 浮动".to_string(),
                },
            ],
            total: round2(base + buffer),
            note: format!(
                "次年预算（{currency}）按近 12 个月实际成本年化估算，仅供参考；含期间一次性大额支出"
            ),
        }
    });

    (next_month, next_year)
}

fn nm_year_month_label(year: i32, month: u32) -> String {
    format!("{year:04}-{month:02}")
}

/// Auto-renew resources whose quoted renewal price is zero are promotional
/// plans and should not appear in renewal reminders.
fn is_free_promo_auto_renew(item: &CloudRenewalItem) -> bool {
    item.auto_renew && item.price.map(|p| p <= 0.005).unwrap_or(false)
}

fn build_balance_advice(
    balance: &CloudBalance,
    daily_avg: f64,
    renewals: &[CloudRenewalItem],
    now: DateTime<Utc>,
) -> CloudBalanceAdvice {
    let available = round2(balance.cash);
    let daily_avg = round2(daily_avg);
    let days_left = if daily_avg > 0.0 {
        Some((available / daily_avg * 10.0).round() / 10.0)
    } else {
        None
    };
    let next_30d_spend = round2(daily_avg * 30.0);
    let horizon = now + Duration::days(30);
    let auto_renew_30d = round2(
        renewals
            .iter()
            .filter(|r| r.is_main && r.auto_renew && r.days_left >= 0)
            .filter(|r| {
                parse_utc(&r.expire_time)
                    .map(|exp| exp <= horizon)
                    .unwrap_or(false)
            })
            .filter_map(|r| r.price)
            .sum::<f64>(),
    );
    let suggested_topup =
        round2((next_30d_spend + auto_renew_30d - available).max(0.0));
    let level = if balance.debt > 0.01 || days_left.map(|d| d < 7.0).unwrap_or(false) {
        "danger"
    } else if suggested_topup > 0.01 || days_left.map(|d| d < 15.0).unwrap_or(false) {
        "warn"
    } else {
        "ok"
    };
    let message = match level {
        "danger" => {
            if balance.debt > 0.01 {
                format!(
                    "账户存在欠费 ¥{:.2}，建议立即充值（建议充值约 ¥{:.2}）",
                    balance.debt, suggested_topup
                )
            } else {
                let days = days_left
                    .map(|d| format!("{d:.1}"))
                    .unwrap_or_else(|| "-".to_string());
                format!("余额预计仅可支撑约 {days} 天，建议立即充值约 ¥{suggested_topup:.2}")
            }
        }
        "warn" => {
            if suggested_topup > 0.01 {
                format!(
                    "按近 7 天典型按需日消耗，余额不足以覆盖未来 30 天支出（含自动续费），建议充值约 ¥{suggested_topup:.2}"
                )
            } else {
                format!(
                    "余额可支撑约 {} 天，接近预警线，请关注",
                    days_left.map(|d| format!("{d:.1}")).unwrap_or_else(|| "-".to_string())
                )
            }
        }
        _ => {
            if let Some(days) = days_left {
                format!("余额充足：按近 7 天典型按需日消耗可支撑约 {days:.1} 天")
            } else {
                "近期无按需日消耗数据，余额暂无需充值".to_string()
            }
        }
    };
    CloudBalanceAdvice {
        available,
        daily_avg,
        days_left,
        next_30d_spend,
        auto_renew_30d,
        suggested_topup,
        level: level.to_string(),
        message,
    }
}

impl App {
    /// Load the cached finance dashboard, or refresh it from the provider when
    /// `refresh` is true. Returns `Ok(None)` when no cached snapshot exists and
    /// `refresh` is false.
    pub async fn get_cloud_finance(
        &self,
        account_ref: &str,
        refresh: bool,
    ) -> Result<Option<CloudFinanceOverview>, AppError> {
        let account = self.resolve_cloud_account(account_ref).await?;
        if !refresh {
            if let Some(cached) = self.cloud_store.get_finance_overview(&account.id).await? {
                return Ok(Some(cached));
            }
            return Ok(None);
        }
        let provider = self.cloud_provider(&account.provider).ok_or_else(|| {
            AppError::InvalidInput(format!(
                "unsupported provider '{}' for account '{}'",
                account.provider, account.name
            ))
        })?;
        let creds = self.load_cloud_credentials(&account).await?;
        let overview = self.collect_cloud_finance(&account, &provider, &creds).await;
        self.cloud_store
            .save_finance_overview(&account.id, &overview)
            .await?;
        Ok(Some(overview))
    }

    async fn collect_cloud_finance(
        &self,
        account: &CloudAccount,
        provider: &std::sync::Arc<dyn ports::CloudProvider>,
        creds: &CloudCredentials,
    ) -> CloudFinanceOverview {
        let now = Utc::now();
        let offset = bj_offset();
        let today = now.with_timezone(&offset).date_naive();
        let today_str = today.format("%Y-%m-%d").to_string();
        let daily_begin = (today - Duration::days(30))
            .format("%Y-%m-%d")
            .to_string();
        let current_period = today.format("%Y-%m").to_string();
        let first_index = today.year() * 12 + (today.month() as i32 - 1) - 11;
        let first_year = first_index.div_euclid(12);
        let first_month = (first_index.rem_euclid(12) + 1) as u32;
        let month_begin = format!("{first_year:04}-{first_month:02}");
        let renew_begin = now - Duration::days(30);
        let renew_end = now + Duration::days(60);

        let ondemand_filter = vec!["3".to_string()];
        let (balance_res, renewals_res, daily_res, ondemand_res, monthly_res, resource_res) = tokio::join!(
            provider.get_account_balance(creds),
            provider.list_renewal_resources(creds, renew_begin, renew_end),
            provider.get_cost_points(creds, &daily_begin, &today_str, 1, "CLOUD_SERVICE_TYPE"),
            provider.get_cost_points_filtered(
                creds,
                &daily_begin,
                &today_str,
                1,
                "CLOUD_SERVICE_TYPE",
                "CHARGING_MODE",
                &ondemand_filter,
            ),
            provider.get_cost_points(creds, &month_begin, &current_period, 2, "CLOUD_SERVICE_TYPE"),
            provider.get_cost_points(creds, &current_period, &current_period, 2, "RESOURCE_ID"),
        );

        let mut errors: Vec<String> = Vec::new();
        let currency = balance_res
            .as_ref()
            .map(|b| b.currency.clone())
            .ok()
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| "CNY".to_string());

        let (balance, balance_error) = match balance_res {
            Ok(b) => (Some(b), None),
            Err(err) => {
                let msg = err.to_string();
                errors.push(format!("账户余额查询失败：{msg}"));
                (None, Some(msg))
            }
        };

        // ---- Renewals ----
        let mut renewal_quote_error = None;
        let (mut renewals, renewals_error) = match renewals_res {
            Ok(list) => (list, None),
            Err(err) => {
                let msg = err.to_string();
                errors.push(format!("续费资源查询失败：{msg}"));
                (Vec::new(), Some(msg))
            }
        };
        for item in &mut renewals {
            item.days_left = parse_utc(&item.expire_time)
                .map(|exp| {
                    let seconds = (exp - now).num_seconds() as f64;
                    (seconds / 86400.0).ceil() as i64
                })
                .unwrap_or(0);
        }
        renewals.sort_by(|a, b| a.expire_time.cmp(&b.expire_time));
        let quote_ids: Vec<String> = renewals
            .iter()
            .filter(|r| r.is_main && r.days_left >= 0 && r.days_left <= 60)
            .map(|r| r.resource_id.clone())
            .collect();
        if !quote_ids.is_empty() {
            match provider.get_renewal_prices(creds, &quote_ids).await {
                Ok(prices) => {
                    for item in &mut renewals {
                        if item.is_main {
                            if let Some(price) = prices.get(&item.resource_id) {
                                item.price = Some(*price);
                            }
                        }
                    }
                }
                Err(err) => {
                    let msg = err.to_string();
                    errors.push(format!("续费询价失败：{msg}"));
                    for item in &mut renewals {
                        if item.is_main && item.days_left >= 0 && item.days_left <= 60 {
                            item.quote_error = Some("续费询价失败".to_string());
                        }
                    }
                    renewal_quote_error = Some(msg);
                }
            }
        }
        // Free auto-renew resources (price ¥0, typically promotional plans)
        // are noise for renewal reminders: drop them entirely.
        renewals.retain(|item| !is_free_promo_auto_renew(item));
        let mut renewals_30d_total = 0.0;
        let mut renewals_30d_auto_total = 0.0;
        let mut renewals_30d_manual_total = 0.0;
        for item in renewals
            .iter()
            .filter(|r| r.is_main && r.days_left >= 0 && r.days_left <= 30)
        {
            if let Some(price) = item.price {
                renewals_30d_total += price;
                if item.auto_renew {
                    renewals_30d_auto_total += price;
                } else {
                    renewals_30d_manual_total += price;
                }
            }
        }

        // ---- Daily costs + pay-as-you-go alerts ----
        let ranking_daily_points: Vec<CloudCostPoint> = match &daily_res {
            Ok(points) => points.clone(),
            Err(_) => Vec::new(),
        };
        let all_daily_sum: f64 = match &daily_res {
            Ok(points) => points
                .iter()
                .filter(|p| p.date.as_str() < today_str.as_str())
                .map(|p| p.amount)
                .sum(),
            Err(_) => 0.0,
        };
        let (spikes, daily_total, spike_last_date, spike_last_total, spike_baseline, spike_error, run_rate, ondemand_sum) =
            match ondemand_res {
                Ok(points) => {
                    let stats = build_daily_stats(&points, &today_str);
                    let spikes = stats
                        .last_date
                        .as_deref()
                        .map(|last| detect_ondemand_alerts(&points, &today_str, last))
                        .unwrap_or_default();
                    let baseline = stats.last_date.as_ref().map(|_| round2(stats.avg7));
                    let sum: f64 = points
                        .iter()
                        .filter(|p| p.date.as_str() < today_str.as_str())
                        .map(|p| p.amount)
                        .sum();
                    (
                        spikes,
                        stats.daily_total,
                        stats.last_date,
                        stats.last_total,
                        baseline,
                        None,
                        stats.median7,
                        sum,
                    )
                }
                Err(err) => {
                    let msg = err.to_string();
                    errors.push(format!("按需费用查询失败：{msg}"));
                    // Fall back to all-mode daily data so the balance advice
                    // still has a run-rate estimate.
                    match &daily_res {
                        Ok(points) => {
                            let stats = build_daily_stats(points, &today_str);
                            let baseline =
                                stats.last_date.as_ref().map(|_| round2(stats.avg7));
                            (
                                Vec::new(),
                                stats.daily_total,
                                stats.last_date,
                                stats.last_total,
                                baseline,
                                Some(msg),
                                stats.median7,
                                all_daily_sum,
                            )
                        }
                        Err(_) => {
                            (Vec::new(), Vec::new(), None, None, None, Some(msg), 0.0, 0.0)
                        }
                    }
                }
            };
        let prepaid_30d_total = round2((all_daily_sum - ondemand_sum).max(0.0));

        // ---- Monthly history ----
        let (monthly, monthly_error) = match monthly_res {
            Ok(points) => (build_monthly(&points), None),
            Err(err) => {
                let msg = err.to_string();
                errors.push(format!("月度费用查询失败：{msg}"));
                (Vec::new(), Some(msg))
            }
        };

        let balance_advice = balance
            .as_ref()
            .map(|b| build_balance_advice(b, run_rate, &renewals, now));
        let (budget_next_month, budget_next_year) = if monthly_error.is_none() {
            build_budgets(&monthly, &renewals, today, &currency)
        } else {
            (None, None)
        };

        // ---- Rankings (current month) ----
        let mut ranking_products: Vec<CloudCostItem> = monthly
            .iter()
            .find(|m| m.period == current_period)
            .map(|m| m.by_product.clone())
            .unwrap_or_default();
        if ranking_products.is_empty() {
            // Fall back to the last 30 days daily totals when the current month
            // has no cost data yet.
            let mut by_product: BTreeMap<String, f64> = BTreeMap::new();
            for p in &ranking_daily_points {
                if p.date.as_str() < today_str.as_str() {
                    *by_product.entry(product_label(&p.dimension)).or_default() += p.amount;
                }
            }
            ranking_products = by_product
                .into_iter()
                .map(|(product, amount)| CloudCostItem {
                    product,
                    amount: round2(amount),
                })
                .collect();
            ranking_products.sort_by(|a, b| {
                b.amount
                    .partial_cmp(&a.amount)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }

        let (ranking_resources, ranking_error) = match resource_res {
            Ok(points) => {
                // dimension values are composite:
                // service:resource_type:resource_id:resource_name
                let mut amounts: BTreeMap<String, (f64, String, Option<String>)> = BTreeMap::new();
                for p in &points {
                    let (rid, name, service_code) = parse_resource_dimension(&p.dimension);
                    let entry = amounts
                        .entry(rid.clone())
                        .or_insert_with(|| (0.0, name.clone().unwrap_or_else(|| rid.clone()), service_code.as_deref().map(product_label)));
                    entry.0 += p.amount;
                    if let Some(service) = service_code.as_deref().map(product_label) {
                        entry.2 = Some(service);
                    }
                }
                let mut names: BTreeMap<String, (String, Option<String>)> = BTreeMap::new();
                if let Ok(instances) = self.cloud_store.list_instances(Some(&account.id)).await {
                    for inst in instances {
                        names.insert(
                            inst.instance_id.clone(),
                            (inst.name.clone(), Some("ecs".to_string())),
                        );
                    }
                }
                if let Ok(resources) = self.cloud_store.list_resources(Some(&account.id)).await {
                    for res in resources {
                        names.entry(res.resource_id.clone()).or_insert((
                            res.name.clone(),
                            Some(res.resource_type.clone()),
                        ));
                    }
                }
                for r in &renewals {
                    names.entry(r.resource_id.clone()).or_insert((
                        r.name.clone(),
                        Some(r.service_type.clone()),
                    ));
                }
                let total: f64 = amounts.values().map(|v| v.0).sum();
                let mut list: Vec<CloudResourceSpend> = amounts
                    .into_iter()
                    .map(|(resource_id, (amount, fallback_name, service_label))| {
                        let (name, resource_type) = names
                            .get(&resource_id)
                            .cloned()
                            .unwrap_or((fallback_name, service_label));
                        CloudResourceSpend {
                            resource_id,
                            name,
                            resource_type,
                            amount: round2(amount),
                            share: if total > 0.0 {
                                round2(amount / total * 100.0)
                            } else {
                                0.0
                            },
                        }
                    })
                    .collect();
                list.sort_by(|a, b| {
                    b.amount
                        .partial_cmp(&a.amount)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                list.truncate(20);
                (list, None)
            }
            Err(err) => {
                let msg = err.to_string();
                errors.push(format!("资源费用排行查询失败：{msg}"));
                (Vec::new(), Some(msg))
            }
        };

        CloudFinanceOverview {
            schema_version: 3,
            account_id: account.id.clone(),
            account_name: account.name.clone(),
            provider: account.provider.clone(),
            currency,
            fetched_at: now,
            balance,
            balance_error,
            balance_advice,
            spikes,
            daily_total,
            prepaid_30d_total,
            spike_last_date,
            spike_last_total,
            spike_baseline,
            spike_error,
            renewals,
            renewals_30d_total: round2(renewals_30d_total),
            renewals_30d_auto_total: round2(renewals_30d_auto_total),
            renewals_30d_manual_total: round2(renewals_30d_manual_total),
            renewals_error,
            renewal_quote_error,
            monthly,
            monthly_error,
            budget_next_month,
            budget_next_year,
            ranking_products,
            ranking_resources,
            ranking_error,
            errors,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_ondemand_surge_on_latest_day() {
        let today = "2026-12-30";
        let mut points = Vec::new();
        for day in 22..=28 {
            points.push(CloudCostPoint {
                date: format!("2026-12-{day:02}"),
                dimension: "hws.service.type.ec2".to_string(),
                amount: 20.0,
            });
            points.push(CloudCostPoint {
                date: format!("2026-12-{day:02}"),
                dimension: "hws.service.type.obs".to_string(),
                amount: 10.0,
            });
        }
        // 2026-12-29 spike on ECS (on-demand)
        points.push(CloudCostPoint {
            date: "2026-12-29".to_string(),
            dimension: "hws.service.type.ec2".to_string(),
            amount: 80.0,
        });
        points.push(CloudCostPoint {
            date: "2026-12-29".to_string(),
            dimension: "hws.service.type.obs".to_string(),
            amount: 10.0,
        });
        let stats = build_daily_stats(&points, today);
        assert_eq!(stats.last_date.as_deref(), Some("2026-12-29"));
        // avg7 covers 12-22..12-28 => 7*(20+10)=210 / 7 = 30
        assert!((stats.avg7 - 30.0).abs() < 0.001);
        let spikes = detect_ondemand_alerts(&points, today, "2026-12-29");
        assert_eq!(spikes.len(), 1);
        assert_eq!(spikes[0].kind, "surge");
        assert_eq!(spikes[0].product, "弹性云服务器 ECS");
        assert!((spikes[0].baseline - 20.0).abs() < 0.001);
        assert!((spikes[0].delta - 60.0).abs() < 0.001);
        assert_eq!(spikes[0].severity, "high");
        assert_eq!(spikes[0].date, "2026-12-29");
    }

    #[test]
    fn detects_new_ondemand_product() {
        let today = "2026-12-30";
        let mut points = Vec::new();
        for day in 22..=28 {
            points.push(CloudCostPoint {
                date: format!("2026-12-{day:02}"),
                dimension: "hws.service.type.obs".to_string(),
                amount: 10.0,
            });
        }
        points.push(CloudCostPoint {
            date: "2026-12-29".to_string(),
            dimension: "hws.service.type.obs".to_string(),
            amount: 10.0,
        });
        // A product never billed on-demand before appears today.
        points.push(CloudCostPoint {
            date: "2026-12-29".to_string(),
            dimension: "hws.service.type.rds".to_string(),
            amount: 3.5,
        });
        let spikes = detect_ondemand_alerts(&points, today, "2026-12-29");
        assert_eq!(spikes.len(), 1);
        assert_eq!(spikes[0].kind, "new");
        assert_eq!(spikes[0].product, "云数据库 RDS");
        assert!((spikes[0].amount - 3.5).abs() < 0.001);
    }

    #[test]
    fn ignores_small_ondemand_changes() {
        let today = "2026-12-30";
        let mut points = Vec::new();
        for day in 22..=28 {
            points.push(CloudCostPoint {
                date: format!("2026-12-{day:02}"),
                dimension: "hws.service.type.ec2".to_string(),
                amount: 10.0,
            });
        }
        // +60% but only +6 yuan (< 10): not an alert.
        points.push(CloudCostPoint {
            date: "2026-12-29".to_string(),
            dimension: "hws.service.type.ec2".to_string(),
            amount: 16.0,
        });
        assert!(detect_ondemand_alerts(&points, today, "2026-12-29").is_empty());
    }

    #[test]
    fn hides_free_auto_renew_promo_items() {
        let base = |auto_renew: bool, price: Option<f64>| CloudRenewalItem {
            resource_id: "r".into(),
            name: "n".into(),
            service_type: "s".into(),
            resource_type: "t".into(),
            spec: None,
            region: None,
            expire_time: "2027-01-18T15:59:59Z".into(),
            days_left: 20,
            auto_renew,
            expire_policy: if auto_renew { Some(3) } else { Some(0) },
            expire_policy_label: "x".into(),
            is_main: true,
            price,
            quote_error: None,
        };
        assert!(is_free_promo_auto_renew(&base(true, Some(0.0))));
        assert!(!is_free_promo_auto_renew(&base(true, Some(10.0))));
        assert!(!is_free_promo_auto_renew(&base(false, Some(0.0))));
        assert!(!is_free_promo_auto_renew(&base(true, None)));
    }

    #[test]
    fn median_run_rate_ignores_one_off_spike() {
        let today = "2026-12-30";
        let mut points = Vec::new();
        for day in 22..=28 {
            let amount = if day == 23 { 500.0 } else { 30.0 };
            points.push(CloudCostPoint {
                date: format!("2026-12-{day:02}"),
                dimension: "hws.service.type.ec2".to_string(),
                amount,
            });
        }
        points.push(CloudCostPoint {
            date: "2026-12-29".to_string(),
            dimension: "hws.service.type.ec2".to_string(),
            amount: 32.0,
        });
        let stats = build_daily_stats(&points, today);
        assert_eq!(stats.last_date.as_deref(), Some("2026-12-29"));
        assert!(stats.avg7 > 90.0);
        assert!((stats.median7 - 30.0).abs() < 0.001);
    }

    #[test]
    fn balance_advice_suggests_topup_when_balance_low() {
        let now = Utc::now();
        let balance = CloudBalance {
            cash: 150.0,
            ..Default::default()
        };
        let advice = build_balance_advice(&balance, 10.0, &[], now);
        // next 30d = 300, available = 150 -> topup 150, days_left = 15
        assert!((advice.next_30d_spend - 300.0).abs() < 0.001);
        assert!((advice.suggested_topup - 150.0).abs() < 0.001);
        assert_eq!(advice.level, "warn");
        assert!((advice.days_left.unwrap() - 15.0).abs() < 0.001);
        // Very low balance flips to danger.
        let low = build_balance_advice(
            &CloudBalance {
                cash: 50.0,
                ..Default::default()
            },
            10.0,
            &[],
            now,
        );
        assert_eq!(low.level, "danger");
    }

    #[test]
    fn budget_next_month_includes_upcoming_renewal_and_buffer() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let monthly = vec![
            CloudMonthlyCost {
                period: "2026-09".into(),
                total: 100.0,
                by_product: vec![],
            },
            CloudMonthlyCost {
                period: "2026-10".into(),
                total: 120.0,
                by_product: vec![],
            },
            CloudMonthlyCost {
                period: "2026-11".into(),
                total: 110.0,
                by_product: vec![],
            },
            CloudMonthlyCost {
                period: "2026-12".into(),
                total: 5000.0,
                by_product: vec![],
            },
        ];
        let renewals = vec![CloudRenewalItem {
            resource_id: "r1".into(),
            name: "r1".into(),
            service_type: "ECS".into(),
            resource_type: "云主机".into(),
            spec: None,
            region: None,
            expire_time: "2027-01-15T00:00:00Z".into(),
            days_left: 16,
            auto_renew: false,
            expire_policy: Some(0),
            expire_policy_label: "宽限期".into(),
            is_main: true,
            price: Some(50.0),
            quote_error: None,
        }];
        let (next_month, next_year) = build_budgets(&monthly, &renewals, today, "CNY");
        let nm = next_month.unwrap();
        // base = trimmed avg of [100,120,110] = 110; +50 renewal; +10% buffer
        // Current month's one-off 5000 must not leak into next month's budget.
        assert!((nm.total - (110.0 + 50.0) * 1.1).abs() < 0.05);
        // next year: trailing months [100,120,110,5000] < 12 => annualized
        let ny = next_year.unwrap();
        let expected_year = (100.0 + 120.0 + 110.0 + 5000.0) / 4.0 * 12.0;
        assert!((ny.total - expected_year * 1.1).abs() < 0.1);
    }
}

