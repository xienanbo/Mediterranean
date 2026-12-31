//! Concrete background tasks registered with the generic scheduler.
//!
//! Every periodic refresh in the desktop app lives here so modules never
//! spawn their own timers. Tasks call application use cases, persist into the
//! existing caches (SQLite / in-memory) and emit small invalidation events.

use std::collections::HashSet;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use application::{GitLabProgressCallback, GitLabSyncProgress};
use scheduler::{Gating, Schedule, Scheduler, TaskSpec};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;

use crate::truncate_for_notification;

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn arg_str(args: &Option<Value>, key: &str) -> Option<String> {
    args.as_ref()?
        .get(key)?
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn emit_data_changed(handle: &AppHandle, domain: &str, args: Value) {
    let _ = handle.emit(
        "data://changed",
        json!({ "domain": domain, "args": args }),
    );
}

pub fn register_desktop_tasks(
    scheduler: &Scheduler,
    app: Arc<application::App>,
    handle: AppHandle,
) {
    register_approval_poll(scheduler, app.clone(), handle.clone());
    register_activity_poll(scheduler, app.clone(), handle.clone());
    register_git_fetch(scheduler, app.clone(), handle.clone());
    register_cloud_assets(scheduler, app.clone(), handle.clone());
    register_cloud_finance(scheduler, app.clone(), handle.clone());
    register_registry_sync(scheduler, app.clone(), handle.clone());
    register_jenkins_sync(scheduler, app.clone(), handle.clone());
    register_gitlab_sync(scheduler, app.clone(), handle.clone());
    register_architecture_runtime(scheduler, app, handle);
}

/// Mirror pending CLI/AI approval requests into OS notifications and push a
/// refresh event to the UI whenever the pending set changes. Always runs at
/// 1s, independent of window focus or the active page.
fn register_approval_poll(scheduler: &Scheduler, app: Arc<application::App>, handle: AppHandle) {
    let shown: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    let next_id = Arc::new(AtomicI32::new(1000));
    let last_signature = Arc::new(Mutex::new(String::new()));
    scheduler.register(
        TaskSpec::new(
            "approval.poll",
            "审批请求轮询与系统通知",
            Schedule::Interval(Duration::from_secs(1)),
            Gating::Always,
        )
        .timeout(Duration::from_secs(5)),
        move |_ctx| {
            let app = app.clone();
            let handle = handle.clone();
            let shown = shown.clone();
            let next_id = next_id.clone();
            let last_signature = last_signature.clone();
            Box::pin(async move {
                let pending = app.pending_approvals().await.map_err(|e| e.to_string())?;
                let now = now_ms();
                let active_list: Vec<_> = pending
                    .into_iter()
                    .filter(|request| request.expires_at > now)
                    .collect();
                let mut ids: Vec<String> = active_list.iter().map(|r| r.id.clone()).collect();
                ids.sort();
                let signature = ids.join(",");
                let changed = {
                    let mut guard = last_signature.lock().unwrap();
                    if *guard != signature {
                        *guard = signature;
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    let _ = handle.emit("approval://refresh", ());
                }
                let active: HashSet<String> = ids.into_iter().collect();
                let mut shown_guard = shown.lock().unwrap();
                shown_guard.retain(|id| active.contains(id));
                for request in &active_list {
                    if shown_guard.contains(&request.id) {
                        continue;
                    }
                    let body = format!(
                        "目标: {}\n命令: {}\n规则: {} - {}",
                        truncate_for_notification(&request.target, 80),
                        truncate_for_notification(&request.command, 180),
                        request.rule_id,
                        truncate_for_notification(&request.reason, 80),
                    );
                    let current_id = next_id.load(Ordering::Relaxed);
                    let wrapped = current_id.wrapping_add(1).max(1000);
                    next_id.store(wrapped, Ordering::Relaxed);
                    let builder = handle
                        .notification()
                        .builder()
                        .id(current_id)
                        .title("Mediterranean 审批请求")
                        .body(body)
                        .action_type_id("mediterranean-approval")
                        .extra("approval_id", request.id.clone());
                    match builder.show() {
                        Ok(()) => {
                            shown_guard.insert(request.id.clone());
                        }
                        Err(err) => {
                            eprintln!("show approval notification failed: {err}");
                        }
                    }
                }
                Ok(json!({ "pending": active_list.len() }))
            })
        },
    );
}

/// Poll the execution activity table while the activity page is open. Cross
/// process writers (CLI/AI) make polling the simplest way to notice changes.
fn register_activity_poll(scheduler: &Scheduler, app: Arc<application::App>, handle: AppHandle) {
    let last_signature = Arc::new(Mutex::new(String::new()));
    scheduler.register(
        TaskSpec::new(
            "activity.poll",
            "执行记录自动刷新",
            Schedule::Interval(Duration::from_secs(5)),
            Gating::ui(&["activity"], Duration::from_secs(5), None, None)
                .with_refresh_on_activate(false)
                .with_min_gap(Duration::from_secs(4)),
        )
        .timeout(Duration::from_secs(10)),
        move |_ctx| {
            let app = app.clone();
            let handle = handle.clone();
            let last_signature = last_signature.clone();
            Box::pin(async move {
                let list = app
                    .list_activity(Some(200))
                    .await
                    .map_err(|e| e.to_string())?;
                let signature = format!(
                    "{}:{}",
                    list.first().map(|record| record.id).unwrap_or(0),
                    list.len()
                );
                let changed = {
                    let mut guard = last_signature.lock().unwrap();
                    if *guard != signature {
                        *guard = signature;
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    emit_data_changed(&handle, "activity", json!({}));
                }
                Ok(json!({ "count": list.len() }))
            })
        },
    );
}

/// Keep local git repositories fresh: every 15s after startup, then 120s while
/// looking at the GitLab/Jenkins pages and 300s in the background or hidden.
fn register_git_fetch(scheduler: &Scheduler, app: Arc<application::App>, handle: AppHandle) {
    scheduler.register(
        TaskSpec::new(
            "git.fetch",
            "后台 Git 拉取/快进",
            Schedule::Interval(Duration::from_secs(300)),
            Gating::ui(
                &["gitlab", "jenkins"],
                Duration::from_secs(120),
                Some(Duration::from_secs(300)),
                Some(Duration::from_secs(300)),
            )
            .with_refresh_on_activate(false)
            .with_min_gap(Duration::from_secs(30)),
        )
        .initial_delay(Duration::from_secs(15))
        .timeout(Duration::from_secs(180)),
        move |ctx| {
            let app = app.clone();
            let handle = handle.clone();
            Box::pin(async move {
                // Scheduled runs pass no args and use the background actor
                // (fetch + fast-forward). Manual triggers pass `{ repo }`
                // (null = all repos) and run with the desktop actor.
                let reports = if ctx.args.is_some() {
                    let repo = arg_str(&ctx.args, "repo");
                    app.fetch_git_repos(
                        repo.as_deref(),
                        false,
                        &application::OperationOptions::desktop(),
                    )
                    .await
                    .map_err(|e| e.to_string())?
                } else {
                    app.background_sync_git().await
                };
                if !reports.is_empty() {
                    let _ = handle.emit("git-sync-result", &reports);
                    emit_data_changed(&handle, "git.fetch", json!({}));
                }
                serde_json::to_value(&reports).map_err(|e| e.to_string())
            })
        },
    );
}

fn register_cloud_assets(scheduler: &Scheduler, app: Arc<application::App>, handle: AppHandle) {
    scheduler.register(
        TaskSpec::new(
            "cloud.assets",
            "云资产同步（实例/扩展资源/费用）",
            Schedule::Interval(Duration::from_secs(300)),
            Gating::ui(
                &["cloud", "architecture"],
                Duration::from_secs(300),
                Some(Duration::from_secs(1800)),
                None,
            )
            .with_min_gap(Duration::from_secs(30)),
        )
        .timeout(Duration::from_secs(180)),
        move |ctx| {
            let app = app.clone();
            let handle = handle.clone();
            Box::pin(async move {
                let account_id = arg_str(&ctx.args, "accountId")
                    .or_else(|| arg_str(&ctx.args, "account_id"));
                let period = arg_str(&ctx.args, "period");
                let results = app
                    .sync_cloud(account_id.as_deref(), period.as_deref())
                    .await
                    .map_err(|e| e.to_string())?;
                emit_data_changed(
                    &handle,
                    "cloud.assets",
                    json!({ "account_id": account_id }),
                );
                serde_json::to_value(&results).map_err(|e| e.to_string())
            })
        },
    );
}

fn register_cloud_finance(scheduler: &Scheduler, app: Arc<application::App>, handle: AppHandle) {
    scheduler.register(
        TaskSpec::new(
            "cloud.finance",
            "云费用看板刷新（余额/续费/按需/月度）",
            Schedule::Interval(Duration::from_secs(300)),
            Gating::ui(
                &["cloud"],
                Duration::from_secs(300),
                Some(Duration::from_secs(1800)),
                None,
            )
            .with_min_gap(Duration::from_secs(60)),
        )
        .timeout(Duration::from_secs(240)),
        move |ctx| {
            let app = app.clone();
            let handle = handle.clone();
            Box::pin(async move {
                let requested = arg_str(&ctx.args, "accountId")
                    .or_else(|| arg_str(&ctx.args, "account_id"));
                let account_ids: Vec<String> = match requested {
                    Some(id) => vec![id],
                    None => app
                        .list_cloud_accounts()
                        .await
                        .map_err(|e| e.to_string())?
                        .into_iter()
                        .map(|account| account.id)
                        .collect(),
                };
                let mut refreshed: Vec<String> = Vec::new();
                let mut errors: Vec<String> = Vec::new();
                for account_id in account_ids {
                    match app.get_cloud_finance(&account_id, true).await {
                        Ok(_) => {
                            refreshed.push(account_id.clone());
                            emit_data_changed(
                                &handle,
                                "cloud.finance",
                                json!({ "account_id": account_id }),
                            );
                        }
                        Err(err) => {
                            errors.push(format!("{account_id}: {err}"));
                        }
                    }
                }
                if !errors.is_empty() && refreshed.is_empty() {
                    return Err(errors.join("; "));
                }
                Ok(json!({ "refreshed": refreshed, "errors": errors }))
            })
        },
    );
}

fn register_registry_sync(scheduler: &Scheduler, app: Arc<application::App>, handle: AppHandle) {
    scheduler.register(
        TaskSpec::new(
            "registry.sync",
            "注册配置中心同步",
            Schedule::Interval(Duration::from_secs(120)),
            Gating::ui(
                &["registry", "architecture"],
                Duration::from_secs(120),
                Some(Duration::from_secs(600)),
                None,
            )
            .with_min_gap(Duration::from_secs(15)),
        )
        .timeout(Duration::from_secs(120)),
        move |ctx| {
            let app = app.clone();
            let handle = handle.clone();
            Box::pin(async move {
                let source_id = arg_str(&ctx.args, "sourceId")
                    .or_else(|| arg_str(&ctx.args, "source_id"));
                let results = app
                    .sync_registry(source_id.as_deref())
                    .await
                    .map_err(|e| e.to_string())?;
                emit_data_changed(&handle, "registry", json!({ "source_id": source_id }));
                serde_json::to_value(&results).map_err(|e| e.to_string())
            })
        },
    );
}

fn register_jenkins_sync(scheduler: &Scheduler, app: Arc<application::App>, handle: AppHandle) {
    scheduler.register(
        TaskSpec::new(
            "jenkins.sync",
            "Jenkins 任务同步",
            Schedule::Interval(Duration::from_secs(120)),
            Gating::ui(
                &["jenkins"],
                Duration::from_secs(120),
                Some(Duration::from_secs(1800)),
                None,
            )
            .with_min_gap(Duration::from_secs(30)),
        )
        .timeout(Duration::from_secs(180)),
        move |ctx| {
            let app = app.clone();
            let handle = handle.clone();
            Box::pin(async move {
                let server = arg_str(&ctx.args, "server");
                let result = app
                    .sync_jenkins(server.as_deref())
                    .await
                    .map_err(|e| e.to_string())?;
                emit_data_changed(&handle, "jenkins", json!({ "server": server }));
                serde_json::to_value(&result).map_err(|e| e.to_string())
            })
        },
    );
}

fn register_gitlab_sync(scheduler: &Scheduler, app: Arc<application::App>, handle: AppHandle) {
    scheduler.register(
        TaskSpec::new(
            "gitlab.sync",
            "GitLab 项目同步/克隆",
            Schedule::Interval(Duration::from_secs(300)),
            Gating::ui(
                &["gitlab"],
                Duration::from_secs(300),
                Some(Duration::from_secs(1800)),
                None,
            )
            .with_min_gap(Duration::from_secs(60)),
        )
        .timeout(Duration::from_secs(900)),
        move |ctx| {
            let app = app.clone();
            let handle = handle.clone();
            Box::pin(async move {
                let requested = arg_str(&ctx.args, "accountId")
                    .or_else(|| arg_str(&ctx.args, "account_id"));
                let account_ids: Vec<String> = match requested {
                    Some(id) => vec![id],
                    None => app
                        .list_gitlab_accounts()
                        .await
                        .map_err(|e| e.to_string())?
                        .into_iter()
                        .map(|account| account.id)
                        .collect(),
                };
                let mut results = Vec::new();
                let mut errors = Vec::new();
                for account_id in account_ids {
                    let progress_handle = handle.clone();
                    let callback: GitLabProgressCallback =
                        Arc::new(move |progress: GitLabSyncProgress| {
                            let _ = progress_handle.emit("gitlab://sync-progress", &progress);
                        });
                    match app.sync_gitlab_account(&account_id, Some(callback)).await {
                        Ok(result) => {
                            emit_data_changed(
                                &handle,
                                "gitlab",
                                json!({ "account_id": account_id }),
                            );
                            results.push(result);
                        }
                        Err(err) => errors.push(format!("{account_id}: {err}")),
                    }
                }
                if results.is_empty() && !errors.is_empty() {
                    return Err(errors.join("; "));
                }
                Ok(json!({ "results": results, "errors": errors }))
            })
        },
    );
}

fn register_architecture_runtime(
    scheduler: &Scheduler,
    app: Arc<application::App>,
    handle: AppHandle,
) {
    scheduler.register(
        TaskSpec::new(
            "architecture.runtime",
            "架构运行时指标/实时流量采集",
            Schedule::Interval(Duration::from_secs(30)),
            Gating::ui(
                &["architecture"],
                Duration::from_secs(30),
                None,
                None,
            )
            .with_refresh_on_activate(false)
            .with_min_gap(Duration::from_secs(5)),
        )
        .timeout(Duration::from_secs(120)),
        move |_ctx| {
            let app = app.clone();
            let handle = handle.clone();
            Box::pin(async move {
                let runtime = app
                    .clone()
                    .get_architecture_runtime()
                    .await
                    .map_err(|e| e.to_string())?;
                emit_data_changed(
                    &handle,
                    "architecture.runtime",
                    json!({ "collected_at": runtime.collected_at }),
                );
                Ok(json!({
                    "metrics": runtime.metrics.len(),
                    "traffic": runtime.traffic.len(),
                    "warnings": runtime.warnings.len(),
                    "collected_at": runtime.collected_at,
                }))
            })
        },
    );
}
