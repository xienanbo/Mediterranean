//! Generic, UI-agnostic background task scheduler.
//!
//! Tasks are declared with a schedule (interval / daily wall-clock time /
//! one-shot delay), a gating policy (always runnable vs. driven by the UI
//! context: focused window + active page), a timeout, single-flight execution
//! and failure backoff. The scheduler runs a single tokio loop and emits small
//! state events; concrete tasks are injected by the shell.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{Datelike, FixedOffset, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{Notify, broadcast, oneshot};

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;
pub type TaskHandler =
    Arc<dyn Fn(TaskRunContext) -> BoxFuture<Result<Value, String>> + Send + Sync>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UiContext {
    pub page: String,
    pub focused: bool,
    pub hidden: bool,
}

impl Default for UiContext {
    fn default() -> Self {
        Self {
            page: "workspace".to_string(),
            focused: false,
            hidden: false,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Schedule {
    /// Fixed interval between runs.
    Interval(Duration),
    /// Every day at local wall-clock time (`tz_offset_minutes`, e.g. 480 for UTC+8).
    DailyAt {
        hour: u32,
        minute: u32,
        tz_offset_minutes: i32,
        catch_up: bool,
    },
    /// Fire once after a delay from registration, then stop.
    OnceAfter(Duration),
}

#[derive(Debug, Clone)]
pub struct UiGating {
    pub pages: Vec<&'static str>,
    pub active: Duration,
    pub inactive: Option<Duration>,
    pub hidden: Option<Duration>,
    pub refresh_on_activate: bool,
    pub min_gap: Duration,
}

#[derive(Debug, Clone)]
pub enum Gating {
    /// Always runs regardless of window focus / active page.
    Always,
    /// Interval depends on UI context.
    Ui(UiGating),
}

impl Gating {
    pub fn ui(
        pages: &[&'static str],
        active: Duration,
        inactive: Option<Duration>,
        hidden: Option<Duration>,
    ) -> Self {
        Gating::Ui(UiGating {
            pages: pages.to_vec(),
            active,
            inactive,
            hidden,
            refresh_on_activate: true,
            min_gap: Duration::from_secs(10),
        })
    }

    pub fn with_refresh_on_activate(mut self, enabled: bool) -> Self {
        if let Gating::Ui(ref mut g) = self {
            g.refresh_on_activate = enabled;
        }
        self
    }

    pub fn with_min_gap(mut self, min_gap: Duration) -> Self {
        if let Gating::Ui(ref mut g) = self {
            g.min_gap = min_gap;
        }
        self
    }
}

#[derive(Debug, Clone)]
pub struct TaskSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub schedule: Schedule,
    pub gating: Gating,
    pub timeout: Duration,
    pub initial_delay: Option<Duration>,
    pub dependents: Vec<&'static str>,
    pub backoff_base: Duration,
    pub backoff_max: Duration,
}

impl TaskSpec {
    pub fn new(id: &'static str, title: &'static str, schedule: Schedule, gating: Gating) -> Self {
        Self {
            id,
            title,
            schedule,
            gating,
            timeout: Duration::from_secs(60),
            initial_delay: None,
            dependents: Vec::new(),
            backoff_base: Duration::from_secs(5),
            backoff_max: Duration::from_secs(300),
        }
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn initial_delay(mut self, delay: Duration) -> Self {
        self.initial_delay = Some(delay);
        self
    }

    pub fn dependents(mut self, dependents: Vec<&'static str>) -> Self {
        self.dependents = dependents;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerSource {
    Schedule,
    Manual,
    Dependency,
}

impl TriggerSource {
    pub fn as_str(self) -> &'static str {
        match self {
            TriggerSource::Schedule => "schedule",
            TriggerSource::Manual => "manual",
            TriggerSource::Dependency => "dependency",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TaskRunContext {
    pub task_id: &'static str,
    pub triggered_by: TriggerSource,
    pub args: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SchedulerEvent {
    Started {
        task_id: String,
        at: i64,
        triggered_by: String,
    },
    Finished {
        task_id: String,
        at: i64,
        ok: bool,
        error: Option<String>,
        triggered_by: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct TaskStatusSnapshot {
    pub id: String,
    pub title: String,
    pub running: bool,
    pub paused: bool,
    pub last_started_ms: Option<i64>,
    pub last_finished_ms: Option<i64>,
    pub last_ok_ms: Option<i64>,
    pub last_error: Option<String>,
    pub next_due_ms: Option<i64>,
    pub effective_interval_secs: Option<u64>,
    pub run_count: u64,
    pub skipped_count: u64,
    pub failure_count: u32,
}

struct TaskState {
    next_due_ms: i64,
    running: bool,
    finished: bool,
    last_started_ms: Option<i64>,
    last_finished_ms: Option<i64>,
    last_ok_ms: Option<i64>,
    last_error: Option<String>,
    run_count: u64,
    skipped_count: u64,
    failure_count: u32,
    waiters: Vec<oneshot::Sender<Result<Value, String>>>,
    pending_trigger: Option<(TriggerSource, Option<Value>)>,
}

struct TaskRuntime {
    spec: TaskSpec,
    handler: TaskHandler,
    state: Mutex<TaskState>,
}

struct SchedulerInner {
    tasks: RwLock<Vec<Arc<TaskRuntime>>>,
    ui: RwLock<UiContext>,
    events: broadcast::Sender<SchedulerEvent>,
    notify: Notify,
}

#[derive(Clone)]
pub struct Scheduler {
    inner: Arc<SchedulerInner>,
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn duration_ms(d: Duration) -> i64 {
    d.as_millis().min(i64::MAX as u128) as i64
}

/// Next occurrence strictly after `now_ms` for a daily wall-clock time.
fn next_daily_ms(hour: u32, minute: u32, tz_offset_minutes: i32, now_ms: i64) -> i64 {
    let offset = FixedOffset::east_opt(tz_offset_minutes.saturating_mul(60))
        .unwrap_or_else(|| FixedOffset::east_opt(0).expect("utc offset"));
    let now = Utc
        .timestamp_millis_opt(now_ms)
        .single()
        .unwrap_or_else(Utc::now)
        .with_timezone(&offset);
    let today = offset
        .with_ymd_and_hms(now.year(), now.month(), now.day(), hour.min(23), minute.min(59), 0)
        .single()
        .unwrap_or(now);
    let target = if today.timestamp_millis() > now_ms {
        today
    } else {
        today + chrono::Duration::days(1)
    };
    target.timestamp_millis()
}

fn effective_interval_ms(ui: &UiContext, spec: &TaskSpec) -> Option<i64> {
    let interval = match &spec.schedule {
        Schedule::Interval(d) => *d,
        _ => return None,
    };
    match &spec.gating {
        Gating::Always => Some(duration_ms(interval)),
        Gating::Ui(g) => {
            if ui.hidden {
                g.hidden.map(duration_ms)
            } else if ui.focused && g.pages.iter().any(|p| *p == ui.page.as_str()) {
                Some(duration_ms(g.active))
            } else {
                g.inactive.map(duration_ms)
            }
        }
    }
}

fn is_active(ui: &UiContext, spec: &TaskSpec) -> bool {
    match &spec.gating {
        Gating::Always => true,
        Gating::Ui(g) => {
            !ui.hidden && ui.focused && g.pages.iter().any(|p| *p == ui.page.as_str())
        }
    }
}

fn initial_due_ms(spec: &TaskSpec, ui: &UiContext, now: i64) -> i64 {
    if let Some(delay) = spec.initial_delay {
        return now + duration_ms(delay);
    }
    match &spec.schedule {
        Schedule::OnceAfter(delay) => now + duration_ms(*delay),
        Schedule::DailyAt {
            hour,
            minute,
            tz_offset_minutes,
            catch_up,
        } => {
            let next = next_daily_ms(*hour, *minute, *tz_offset_minutes, now);
            if *catch_up {
                let offset = FixedOffset::east_opt(tz_offset_minutes.saturating_mul(60))
                    .unwrap_or_else(|| FixedOffset::east_opt(0).expect("utc offset"));
                let now_local = Utc
                    .timestamp_millis_opt(now)
                    .single()
                    .unwrap_or_else(Utc::now)
                    .with_timezone(&offset);
                let prev = next - 24 * 3600 * 1000;
                let prev_local = Utc
                    .timestamp_millis_opt(prev)
                    .single()
                    .unwrap_or_else(Utc::now)
                    .with_timezone(&offset);
                if prev <= now
                    && prev_local.year() == now_local.year()
                    && prev_local.month() == now_local.month()
                    && prev_local.day() == now_local.day()
                {
                    return now;
                }
            }
            next
        }
        Schedule::Interval(_) => match effective_interval_ms(ui, spec) {
            Some(interval) => now + interval,
            None => i64::MAX,
        },
    }
}

fn backoff_ms(spec: &TaskSpec, failures: u32) -> i64 {
    let base = duration_ms(spec.backoff_base).max(1);
    let max = duration_ms(spec.backoff_max).max(base);
    let shift = failures.saturating_sub(1).min(16);
    base.saturating_mul(1i64 << shift).min(max)
}

impl SchedulerInner {
    fn mark_due(self: &Arc<Self>, task_id: &str, source: TriggerSource, args: Option<Value>) {
        let tasks = self.tasks.read().unwrap().clone();
        for task in tasks {
            if task.spec.id != task_id {
                continue;
            }
            let mut st = task.state.lock().unwrap();
            if st.finished {
                continue;
            }
            if st.running {
                if st.pending_trigger.is_none() {
                    st.pending_trigger = Some((source, args.clone()));
                }
            } else if st.pending_trigger.is_none() || source == TriggerSource::Manual {
                st.pending_trigger = Some((source, args.clone()));
                st.next_due_ms = now_ms();
            }
            break;
        }
        self.notify.notify_one();
    }
}

impl Scheduler {
    pub fn new() -> Self {
        let (events, _) = broadcast::channel(256);
        Self {
            inner: Arc::new(SchedulerInner {
                tasks: RwLock::new(Vec::new()),
                ui: RwLock::new(UiContext::default()),
                events,
                notify: Notify::new(),
            }),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<SchedulerEvent> {
        self.inner.events.subscribe()
    }

    pub fn register<F>(&self, spec: TaskSpec, handler: F)
    where
        F: Fn(TaskRunContext) -> BoxFuture<Result<Value, String>> + Send + Sync + 'static,
    {
        let now = now_ms();
        let ui = self.inner.ui.read().unwrap().clone();
        let next_due_ms = initial_due_ms(&spec, &ui, now);
        let runtime = Arc::new(TaskRuntime {
            spec,
            handler: Arc::new(handler),
            state: Mutex::new(TaskState {
                next_due_ms,
                running: false,
                finished: false,
                last_started_ms: None,
                last_finished_ms: None,
                last_ok_ms: None,
                last_error: None,
                run_count: 0,
                skipped_count: 0,
                failure_count: 0,
                waiters: Vec::new(),
                pending_trigger: None,
            }),
        });
        self.inner.tasks.write().unwrap().push(runtime);
        self.inner.notify.notify_one();
    }

    pub fn set_ui_context(&self, context: UiContext) {
        let old = {
            let mut ui = self.inner.ui.write().unwrap();
            let old = ui.clone();
            *ui = context.clone();
            old
        };
        if old == context {
            return;
        }
        let now = now_ms();
        let tasks = self.inner.tasks.read().unwrap().clone();
        for task in tasks {
            let spec = &task.spec;
            if matches!(spec.gating, Gating::Always) && matches!(spec.schedule, Schedule::Interval(_)) {
                continue;
            }
            let old_active = is_active(&old, spec);
            let new_active = is_active(&context, spec);
            let mut st = task.state.lock().unwrap();
            if st.finished || st.running || st.pending_trigger.is_some() {
                continue;
            }
            // A configured first-run delay (e.g. background git fetch 15s after
            // startup) must not be overridden by UI context changes.
            if st.last_started_ms.is_none() && spec.initial_delay.is_some() {
                continue;
            }
            match &spec.schedule {
                Schedule::DailyAt { .. } | Schedule::OnceAfter(_) => {
                    // Fixed-time / one-shot tasks are not affected by visibility.
                }
                Schedule::Interval(_) => {
                    let activated = !old_active && new_active;
                    if activated {
                        if let Gating::Ui(g) = &spec.gating {
                            if g.refresh_on_activate {
                                let min_gap = duration_ms(g.min_gap);
                                let due_now = match st.last_finished_ms {
                                    None => true,
                                    Some(last) => now.saturating_sub(last) >= min_gap,
                                };
                                if due_now {
                                    st.next_due_ms = now;
                                    continue;
                                }
                            }
                        }
                    }
                    let anchor = st.last_finished_ms.unwrap_or(now);
                    st.next_due_ms = match effective_interval_ms(&context, spec) {
                        Some(interval) => anchor.saturating_add(interval),
                        None => i64::MAX,
                    };
                }
            }
        }
        self.inner.notify.notify_one();
    }

    pub fn ui_context(&self) -> UiContext {
        self.inner.ui.read().unwrap().clone()
    }

    /// Trigger a task immediately. With `wait = true` the call resolves with
    /// the result of the current (or newly started) run, coalescing with any
    /// run already in flight.
    pub async fn trigger(
        &self,
        task_id: &str,
        args: Option<Value>,
        wait: bool,
    ) -> Result<Value, String> {
        let tasks = self.inner.tasks.read().unwrap().clone();
        let task = tasks
            .into_iter()
            .find(|task| task.spec.id == task_id)
            .ok_or_else(|| format!("unknown task '{task_id}'"))?;
        let rx = if wait {
            let (tx, rx) = oneshot::channel();
            let mut st = task.state.lock().unwrap();
            if st.finished {
                return Err(format!("task '{task_id}' has already finished"));
            }
            st.waiters.push(tx);
            if !st.running && st.pending_trigger.is_none() {
                st.pending_trigger = Some((TriggerSource::Manual, args));
                st.next_due_ms = now_ms();
            }
            drop(st);
            self.inner.notify.notify_one();
            Some(rx)
        } else {
            let mut st = task.state.lock().unwrap();
            if st.finished {
                return Err(format!("task '{task_id}' has already finished"));
            }
            if st.running {
                st.skipped_count += 1;
            } else if st.pending_trigger.is_none() {
                st.pending_trigger = Some((TriggerSource::Manual, args));
                st.next_due_ms = now_ms();
            }
            drop(st);
            self.inner.notify.notify_one();
            None
        };
        match rx {
            Some(rx) => rx
                .await
                .map_err(|_| format!("task '{task_id}' waiter was dropped"))?,
            None => Ok(serde_json::json!({ "accepted": true })),
        }
    }

    pub fn status(&self) -> Vec<TaskStatusSnapshot> {
        let ui = self.inner.ui.read().unwrap().clone();
        let tasks = self.inner.tasks.read().unwrap().clone();
        tasks
            .iter()
            .map(|task| {
                let st = task.state.lock().unwrap();
                let effective = effective_interval_ms(&ui, &task.spec);
                let paused = matches!(task.spec.gating, Gating::Ui(_))
                    && matches!(task.spec.schedule, Schedule::Interval(_))
                    && effective.is_none();
                TaskStatusSnapshot {
                    id: task.spec.id.to_string(),
                    title: task.spec.title.to_string(),
                    running: st.running,
                    paused,
                    last_started_ms: st.last_started_ms,
                    last_finished_ms: st.last_finished_ms,
                    last_ok_ms: st.last_ok_ms,
                    last_error: st.last_error.clone(),
                    next_due_ms: if st.running || st.finished || paused {
                        None
                    } else if st.next_due_ms >= i64::MAX / 2 {
                        None
                    } else {
                        Some(st.next_due_ms)
                    },
                    effective_interval_secs: effective.map(|ms| (ms / 1000).max(0) as u64),
                    run_count: st.run_count,
                    skipped_count: st.skipped_count,
                    failure_count: st.failure_count,
                }
            })
            .collect()
    }

    /// Run the scheduling loop forever. Spawn this once.
    pub async fn run(&self) {
        loop {
            let now = now_ms();
            let mut next_wake = i64::MAX;
            let tasks = self.inner.tasks.read().unwrap().clone();
            for task in tasks {
                let mut to_spawn = None;
                {
                    let mut st = task.state.lock().unwrap();
                    if st.running || st.finished {
                        continue;
                    }
                    if st.next_due_ms <= now {
                        st.running = true;
                        st.last_started_ms = Some(now);
                        st.run_count += 1;
                        st.next_due_ms = i64::MAX;
                        let (source, args) = st
                            .pending_trigger
                            .take()
                            .unwrap_or((TriggerSource::Schedule, None));
                        to_spawn = Some((source, args, task.spec.clone()));
                    } else if st.next_due_ms < next_wake {
                        next_wake = st.next_due_ms;
                    }
                }
                if let Some((source, args, spec)) = to_spawn {
                    let inner = self.inner.clone();
                    let handler = task.handler.clone();
                    let task = task.clone();
                    let task_id = spec.id;
                    let _ = self.inner.events.send(SchedulerEvent::Started {
                        task_id: task_id.to_string(),
                        at: now,
                        triggered_by: source.as_str().to_string(),
                    });
                    tokio::spawn(async move {
                        let context = TaskRunContext {
                            task_id,
                            triggered_by: source,
                            args,
                        };
                        let result = match tokio::time::timeout(spec.timeout, (handler)(context)).await {
                            Ok(result) => result,
                            Err(_) => Err(format!(
                                "task '{task_id}' timed out after {}s",
                                spec.timeout.as_secs()
                            )),
                        };
                        let finished_at = now_ms();
                        let ui = inner.ui.read().unwrap().clone();
                        let ok = result.is_ok();
                        let error = result.as_ref().err().cloned();
                        let waiters = {
                            let mut st = task.state.lock().unwrap();
                            st.running = false;
                            st.last_finished_ms = Some(finished_at);
                            match &result {
                                Ok(_) => {
                                    st.last_ok_ms = Some(finished_at);
                                    st.last_error = None;
                                    st.failure_count = 0;
                                    if matches!(spec.schedule, Schedule::OnceAfter(_)) {
                                        st.finished = true;
                                        st.next_due_ms = i64::MAX;
                                    } else if st.pending_trigger.is_some() {
                                        st.next_due_ms = finished_at;
                                    } else {
                                        st.next_due_ms = match &spec.schedule {
                                            Schedule::DailyAt {
                                                hour,
                                                minute,
                                                tz_offset_minutes,
                                                ..
                                            } => next_daily_ms(
                                                *hour,
                                                *minute,
                                                *tz_offset_minutes,
                                                finished_at,
                                            ),
                                            Schedule::Interval(_) => {
                                                match effective_interval_ms(&ui, &spec) {
                                                    Some(interval) => {
                                                        finished_at.saturating_add(interval)
                                                    }
                                                    None => i64::MAX,
                                                }
                                            }
                                            Schedule::OnceAfter(_) => i64::MAX,
                                        };
                                    }
                                }
                                Err(message) => {
                                    st.last_error = Some(message.clone());
                                    st.failure_count = st.failure_count.saturating_add(1);
                                    if matches!(spec.schedule, Schedule::OnceAfter(_)) {
                                        // Keep retrying with backoff until the one-shot succeeds.
                                    }
                                    st.next_due_ms = finished_at
                                        .saturating_add(backoff_ms(&spec, st.failure_count));
                                }
                            }
                            std::mem::take(&mut st.waiters)
                        };
                        let _ = inner.events.send(SchedulerEvent::Finished {
                            task_id: task_id.to_string(),
                            at: finished_at,
                            ok,
                            error: error.clone(),
                            triggered_by: source.as_str().to_string(),
                        });
                        for waiter in waiters {
                            let _ = waiter.send(result.clone());
                        }
                        if ok {
                            for dep in &spec.dependents {
                                inner.mark_due(dep, TriggerSource::Dependency, None);
                            }
                        }
                        inner.notify.notify_one();
                    });
                }
            }
            let delay_ms = if next_wake >= i64::MAX / 2 {
                60_000
            } else {
                next_wake.saturating_sub(now_ms()).clamp(1, 60_000)
            };
            let notified = self.inner.notify.notified();
            tokio::pin!(notified);
            tokio::select! {
                _ = &mut notified => {}
                _ = tokio::time::sleep(Duration::from_millis(delay_ms as u64)) => {}
            }
        }
    }
}

impl Default for Scheduler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Timelike;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn counter_task(
        counter: Arc<AtomicU32>,
        result: Value,
    ) -> impl Fn(TaskRunContext) -> BoxFuture<Result<Value, String>> + Send + Sync + 'static {
        move |_ctx| {
            let counter = counter.clone();
            let result = result.clone();
            Box::pin(async move {
                counter.fetch_add(1, Ordering::SeqCst);
                Ok(result)
            })
        }
    }

    #[tokio::test]
    async fn ui_gating_switches_intervals_and_pauses_when_hidden() {
        let counter = Arc::new(AtomicU32::new(0));
        let scheduler = Scheduler::new();
        scheduler.register(
            TaskSpec::new(
                "wiki",
                "UI task",
                Schedule::Interval(Duration::from_millis(40)),
                Gating::ui(
                    &["cloud"],
                    Duration::from_millis(30),
                    Some(Duration::from_millis(500)),
                    None,
                )
                .with_min_gap(Duration::from_millis(0)),
            ),
            counter_task(counter.clone(), serde_json::json!("ok")),
        );
        let handle = scheduler.clone();
        let runner = tokio::spawn(async move { handle.run().await });

        // Inactive by default: the 500ms background interval should not fire early.
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(counter.load(Ordering::SeqCst), 0);

        // Focus the matching page: refresh_on_activate fires immediately.
        scheduler.set_ui_context(UiContext {
            page: "cloud".into(),
            focused: true,
            hidden: false,
        });
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert!(counter.load(Ordering::SeqCst) >= 1);

        // Hidden: paused (hidden_secs = None).
        let before = counter.load(Ordering::SeqCst);
        scheduler.set_ui_context(UiContext {
            page: "cloud".into(),
            focused: true,
            hidden: true,
        });
        tokio::time::sleep(Duration::from_millis(120)).await;
        assert_eq!(counter.load(Ordering::SeqCst), before);
        let status = scheduler.status();
        assert!(status[0].paused);

        runner.abort();
    }

    #[tokio::test]
    async fn manual_triggers_coalesce_into_one_inflight_run() {
        let counter = Arc::new(AtomicU32::new(0));
        let scheduler = Scheduler::new();
        let c = counter.clone();
        scheduler.register(
            TaskSpec::new(
                "slow",
                "slow task",
                Schedule::Interval(Duration::from_secs(3600)),
                Gating::Always,
            )
            .timeout(Duration::from_secs(5)),
            move |_ctx| {
                let c = c.clone();
                Box::pin(async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(80)).await;
                    Ok(serde_json::json!("done"))
                })
            },
        );
        let handle = scheduler.clone();
        let runner = tokio::spawn(async move { handle.run().await });
        let (a, b) = tokio::join!(
            scheduler.trigger("slow", None, true),
            scheduler.trigger("slow", None, true)
        );
        assert_eq!(a.unwrap(), serde_json::json!("done"));
        assert_eq!(b.unwrap(), serde_json::json!("done"));
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        runner.abort();
    }

    #[tokio::test]
    async fn timeout_is_reported_and_sets_backoff() {
        let scheduler = Scheduler::new();
        scheduler.register(
            TaskSpec::new(
                "hang",
                "hanging task",
                Schedule::Interval(Duration::from_secs(3600)),
                Gating::Always,
            )
            .timeout(Duration::from_millis(30)),
            |_ctx| {
                Box::pin(async move {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    Ok(Value::Null)
                })
            },
        );
        let handle = scheduler.clone();
        let runner = tokio::spawn(async move { handle.run().await });
        let err = scheduler.trigger("hang", None, true).await.unwrap_err();
        assert!(err.contains("timed out"), "unexpected error: {err}");
        let status = scheduler.status();
        assert_eq!(status[0].failure_count, 1);
        assert!(status[0].last_error.as_deref().unwrap_or("").contains("timed out"));
        assert!(status[0].next_due_ms.unwrap_or(0) > now_ms());
        runner.abort();
    }

    #[tokio::test]
    async fn dependent_task_is_triggered_after_success() {
        let parent_runs = Arc::new(AtomicU32::new(0));
        let child_runs = Arc::new(AtomicU32::new(0));
        let scheduler = Scheduler::new();
        scheduler.register(
            TaskSpec::new(
                "parent",
                "parent",
                Schedule::Interval(Duration::from_secs(3600)),
                Gating::Always,
            )
            .dependents(vec!["child"]),
            counter_task(parent_runs.clone(), serde_json::json!("p")),
        );
        scheduler.register(
            TaskSpec::new(
                "child",
                "child",
                Schedule::Interval(Duration::from_secs(3600)),
                Gating::Always,
            ),
            counter_task(child_runs.clone(), serde_json::json!("c")),
        );
        let handle = scheduler.clone();
        let runner = tokio::spawn(async move { handle.run().await });
        scheduler.trigger("parent", None, true).await.unwrap();
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert_eq!(parent_runs.load(Ordering::SeqCst), 1);
        assert_eq!(child_runs.load(Ordering::SeqCst), 1);
        runner.abort();
    }

    #[tokio::test]
    async fn once_after_runs_single_time() {
        let counter = Arc::new(AtomicU32::new(0));
        let scheduler = Scheduler::new();
        scheduler.register(
            TaskSpec::new(
                "once",
                "one shot",
                Schedule::OnceAfter(Duration::from_millis(20)),
                Gating::Always,
            ),
            counter_task(counter.clone(), serde_json::json!("ok")),
        );
        let handle = scheduler.clone();
        let runner = tokio::spawn(async move { handle.run().await });
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        assert!(scheduler.trigger("once", None, false).await.is_err());
        runner.abort();
    }

    #[test]
    fn daily_schedule_computes_next_occurrence_and_catch_up() {
        let offset = 8 * 60;
        // 2026-01-01 07:00 UTC+8 = 2025-12-31 23:00 UTC
        let now = Utc
            .with_ymd_and_hms(2025, 12, 31, 23, 0, 0)
            .single()
            .unwrap()
            .timestamp_millis();
        let next = next_daily_ms(8, 0, offset, now);
        let next_dt = Utc
            .timestamp_millis_opt(next)
            .single()
            .unwrap()
            .with_timezone(&FixedOffset::east_opt(offset * 60).unwrap());
        assert_eq!(next_dt.day(), 1);
        assert_eq!(next_dt.hour(), 8);
        assert_eq!(next_dt.minute(), 0);

        // At exactly 08:00 next occurrence is tomorrow.
        let at = next;
        let following = next_daily_ms(8, 0, offset, at);
        assert_eq!(following - at, 24 * 3600 * 1000);

        // catch_up: registered at 09:00 runs immediately.
        let spec = TaskSpec::new(
            "daily",
            "daily",
            Schedule::DailyAt {
                hour: 8,
                minute: 0,
                tz_offset_minutes: offset,
                catch_up: true,
            },
            Gating::Always,
        );
        let nine = at + 3600 * 1000;
        assert_eq!(initial_due_ms(&spec, &UiContext::default(), nine), nine);

        let no_catch = TaskSpec::new(
            "daily2",
            "daily2",
            Schedule::DailyAt {
                hour: 8,
                minute: 0,
                tz_offset_minutes: offset,
                catch_up: false,
            },
            Gating::Always,
        );
        assert!(initial_due_ms(&no_catch, &UiContext::default(), nine) > nine);
    }

    #[test]
    fn ui_context_activation_respects_min_gap() {
        let counter = Arc::new(AtomicU32::new(0));
        let scheduler = Scheduler::new();
        scheduler.register(
            TaskSpec::new(
                "mv",
                "mvgap",
                Schedule::Interval(Duration::from_secs(300)),
                Gating::ui(&["cloud"], Duration::from_secs(60), None, None)
                    .with_min_gap(Duration::from_secs(60)),
            ),
            counter_task(counter, Value::Null),
        );
        let now = now_ms();
        {
            let tasks = scheduler.inner.tasks.read().unwrap();
            let mut st = tasks[0].state.lock().unwrap();
            st.last_finished_ms = Some(now - 5_000);
        }
        scheduler.set_ui_context(UiContext {
            page: "cloud".into(),
            focused: true,
            hidden: false,
        });
        let tasks = scheduler.inner.tasks.read().unwrap();
        let st = tasks[0].state.lock().unwrap();
        // Within min_gap: not scheduled immediately.
        assert!(st.next_due_ms > now + 50_000);
    }

    #[test]
    fn never_run_task_without_refresh_on_activate_waits_full_interval() {
        let scheduler = Scheduler::new();
        scheduler.register(
            TaskSpec::new(
                "nr",
                "never run",
                Schedule::Interval(Duration::from_secs(30)),
                Gating::ui(&["architecture"], Duration::from_secs(30), None, None)
                    .with_refresh_on_activate(false),
            ),
            |_ctx| Box::pin(async { Ok(Value::Null) }),
        );
        scheduler.set_ui_context(UiContext {
            page: "architecture".into(),
            focused: true,
            hidden: false,
        });
        let tasks = scheduler.inner.tasks.read().unwrap();
        let st = tasks[0].state.lock().unwrap();
        assert!(st.next_due_ms > now_ms() + 25_000);
    }

    #[test]
    fn unknown_trigger_is_an_error() {
        let scheduler = Scheduler::new();
        let err = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(scheduler.trigger("missing", None, false))
            .unwrap_err();
        assert!(err.contains("unknown task"));
    }
}
