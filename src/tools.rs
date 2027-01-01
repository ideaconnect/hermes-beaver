//! The tools behind `hermes-beaver call`. Scripts report here, never the model: the
//! Hermes gate scripts send their whole picture with `sync` (see REPORTING.md).

use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::display::{LEFT_ALONE, Mode, Monitor, Request, Schedule, next_change, wants_off};
use crate::store::{Store, now, read_display, write_display};

const MAX_TITLE: usize = 300;
const MAX_NOTE: usize = 500;
/// Most entries in each list of one `sync`.
const MAX_SYNC_ITEMS: usize = 500;

#[derive(Debug)]
pub enum ToolError {
    /// The tool name doesn't exist.
    UnknownTool(String),
    /// Bad arguments or a request that doesn't fit the current state.
    Invalid(String),
    /// Database or other internal failure.
    Internal(anyhow::Error),
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownTool(n) => write!(f, "unknown tool `{n}`"),
            Self::Invalid(m) => f.write_str(m),
            Self::Internal(e) => write!(f, "internal error: {e:#}"),
        }
    }
}

impl From<rusqlite::Error> for ToolError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Internal(e.into())
    }
}

fn invalid<T>(msg: impl Into<String>) -> Result<T, ToolError> {
    Err(ToolError::Invalid(msg.into()))
}

/// Runs one tool. `args` must be a JSON object. `monitor` is `[display]` from the
/// config; only the display tools use it.
pub fn call(
    store: &mut Store,
    monitor: &Monitor,
    name: &str,
    args: Value,
) -> Result<Value, ToolError> {
    call_with(store, monitor, name, args, now())
}

/// `call` at a given time, without a monitor schedule.
pub fn call_at(store: &mut Store, name: &str, args: Value, ts: i64) -> Result<Value, ToolError> {
    call_with(store, &Monitor::default(), name, args, ts)
}

/// The tools that switch the monitor.
const DISPLAY_TOOLS: &[&str] = &["display_off", "display_on", "display_vacation"];

pub fn call_with(
    store: &mut Store,
    monitor: &Monitor,
    name: &str,
    args: Value,
    ts: i64,
) -> Result<Value, ToolError> {
    let args = if args.is_null() { json!({}) } else { args };
    if !args.is_object() {
        return invalid("arguments must be a JSON object");
    }
    // Nothing is stored either: turning switching back on later starts from the
    // requests made before it was turned off, not from ones nobody saw act.
    if !monitor.enabled && DISPLAY_TOOLS.contains(&name) {
        return invalid(LEFT_ALONE);
    }
    let schedule = &monitor.schedule;
    let tx = store
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let out = match name {
        "task_start" => task_start(&tx, parse(args)?, ts),
        "task_update" => task_update(&tx, parse(args)?, ts),
        "task_finish" => task_finish(&tx, parse(args)?, ts),
        "queue_set" => queue_set(&tx, parse(args)?, ts),
        "task_closed" => task_closed(&tx, parse(args)?, ts),
        "sync" => sync(&tx, parse(args)?, ts),
        "display_off" => display_off(&tx, schedule, parse(args)?, ts),
        "display_on" => set_display(&tx, schedule, Mode::On, None, ts),
        "display_vacation" => set_display(&tx, schedule, Mode::Vacation, None, ts),
        other => Err(ToolError::UnknownTool(other.to_owned())),
    }?;
    tx.commit()?;
    Ok(out)
}

fn parse<T: for<'de> Deserialize<'de>>(args: Value) -> Result<T, ToolError> {
    serde_json::from_value(args).map_err(|e| ToolError::Invalid(format!("invalid arguments: {e}")))
}

fn clean(s: Option<String>, max: usize) -> Option<String> {
    let s = s?.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() {
        return None;
    }
    Some(if s.chars().count() > max {
        s.chars().take(max - 1).chain(['…']).collect()
    } else {
        s
    })
}

fn event(
    tx: &Transaction,
    ts: i64,
    kind: &str,
    task_id: Option<i64>,
    payload: Value,
) -> Result<(), ToolError> {
    tx.execute(
        "INSERT INTO events (ts, kind, task_id, payload) VALUES (?1, ?2, ?3, ?4)",
        params![ts, kind, task_id, payload.to_string()],
    )?;
    Ok(())
}

#[derive(Deserialize)]
struct StartArgs {
    source: String,
    title: String,
    kind: Option<String>,
    #[serde(rename = "ref")]
    reference: Option<String>,
    url: Option<String>,
    cron_job_id: Option<String>,
    agent: Option<String>,
}

fn task_start(tx: &Transaction, a: StartArgs, ts: i64) -> Result<Value, ToolError> {
    let source = a.source.trim().to_lowercase();
    if !matches!(source.as_str(), "github" | "telegram" | "direct") {
        return invalid("source must be one of: github, telegram, direct");
    }
    let Some(title) = clean(Some(a.title), MAX_TITLE) else {
        return invalid("title must not be empty");
    };
    let agent = agent_id(a.agent)?;
    let reference = clean(a.reference, 200);
    if let Some(r) = &reference {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM tasks WHERE ref = ?1 AND status IN ('working', 'waiting_feedback')
                 ORDER BY id DESC LIMIT 1",
                [r],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            return Ok(json!({"id": id, "existing": true}));
        }
    }
    tx.execute(
        "INSERT INTO tasks (source, kind, title, ref, url, cron_job_id, agent, status,
                            created_at, started_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'working', ?8, ?8, ?8)",
        params![
            source,
            clean(a.kind, 20).map(|k| k.to_lowercase()),
            title,
            reference,
            clean(a.url, 500),
            clean(a.cron_job_id, 64),
            agent,
            ts
        ],
    )?;
    let id = tx.last_insert_rowid();
    if let Some(r) = &reference {
        // It's running now, so it's no longer queued.
        tx.execute("DELETE FROM queue_items WHERE ref = ?1", [r])?;
    }
    event(tx, ts, "task_started", Some(id), json!({"source": source}))?;
    Ok(json!({"id": id, "existing": false}))
}

#[derive(Deserialize)]
struct Target {
    id: Option<i64>,
    #[serde(rename = "ref")]
    reference: Option<String>,
}

/// Resolves to an unfinished task: by id, or the newest unfinished task with the ref.
fn resolve_open(tx: &Transaction, t: &Target) -> Result<i64, ToolError> {
    let (id, status): (i64, String) = match (&t.id, &t.reference) {
        (Some(id), _) => match tx
            .query_row("SELECT id, status FROM tasks WHERE id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?
        {
            Some(row) => row,
            None => return invalid(format!("no task with id {id}")),
        },
        (None, Some(r)) => match tx
            .query_row(
                "SELECT id, status FROM tasks WHERE ref = ?1
                 AND status IN ('working', 'waiting_feedback') ORDER BY id DESC LIMIT 1",
                [r.trim()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
        {
            Some(row) => row,
            None => return invalid(format!("no unfinished task with ref {r}")),
        },
        (None, None) => return invalid("pass either id or ref"),
    };
    if !matches!(status.as_str(), "working" | "waiting_feedback") {
        return invalid(format!("task {id} is already finished ({status})"));
    }
    Ok(id)
}

#[derive(Deserialize)]
struct UpdateArgs {
    #[serde(flatten)]
    target: Target,
    status: String,
    note: Option<String>,
}

fn task_update(tx: &Transaction, a: UpdateArgs, ts: i64) -> Result<Value, ToolError> {
    let status = a.status.trim();
    if !matches!(status, "working" | "waiting_feedback") {
        return invalid("status must be working or waiting_feedback");
    }
    let id = resolve_open(tx, &a.target)?;
    let previous: String =
        tx.query_row("SELECT status FROM tasks WHERE id = ?1", [id], |r| r.get(0))?;
    tx.execute(
        "UPDATE tasks SET status = ?1, note = ?2, updated_at = ?3 WHERE id = ?4",
        params![status, clean(a.note, MAX_NOTE), ts, id],
    )?;
    let kind = if status == "waiting_feedback" && previous != "waiting_feedback" {
        "feedback_needed"
    } else {
        "task_updated"
    };
    event(tx, ts, kind, Some(id), json!({"status": status}))?;
    Ok(json!({"id": id, "status": status}))
}

#[derive(Deserialize)]
struct FinishArgs {
    #[serde(flatten)]
    target: Target,
    outcome: String,
    summary: Option<String>,
    pr_url: Option<String>,
}

fn task_finish(tx: &Transaction, a: FinishArgs, ts: i64) -> Result<Value, ToolError> {
    let outcome = a.outcome.trim();
    if !matches!(outcome, "done" | "failed" | "skipped") {
        return invalid("outcome must be done, failed or skipped");
    }
    let id = resolve_open(tx, &a.target)?;
    finish(
        tx,
        id,
        outcome,
        clean(a.summary, MAX_NOTE),
        clean(a.pr_url, 500),
        false,
        ts,
    )?;
    Ok(json!({"id": id, "outcome": outcome}))
}

/// Shared by `task_finish` and reconciliation.
pub(crate) fn finish(
    tx: &Transaction,
    id: i64,
    outcome: &str,
    summary: Option<String>,
    pr_url: Option<String>,
    reconciled: bool,
    ts: i64,
) -> Result<(), ToolError> {
    tx.execute(
        "UPDATE tasks SET status = ?1, summary = COALESCE(?2, summary), pr_url = COALESCE(?3, pr_url),
                          finished_at = ?4, updated_at = ?4, reconciled = ?5
         WHERE id = ?6",
        params![outcome, summary, pr_url, ts, reconciled, id],
    )?;
    event(
        tx,
        ts,
        "task_finished",
        Some(id),
        json!({"outcome": outcome, "reconciled": reconciled}),
    )
}

#[derive(Deserialize, PartialEq, Debug, Clone)]
struct QueueItem {
    #[serde(rename = "ref")]
    reference: Option<String>,
    mode: Option<String>,
    title: String,
    url: Option<String>,
    agent: Option<String>,
    note: Option<String>,
    /// `sync` only: the reporter's id of a run that went back into the queue (not stored).
    job: Option<String>,
}

#[derive(Deserialize)]
struct QueueArgs {
    items: Vec<QueueItem>,
}

fn queue_set(tx: &Transaction, a: QueueArgs, ts: i64) -> Result<Value, ToolError> {
    let items = clean_queue(a.items, "items")?;
    let changed = replace_queue(tx, "", &items, ts)?;
    Ok(json!({"changed": changed, "count": items.len()}))
}

fn clean_queue(raw: Vec<QueueItem>, what: &str) -> Result<Vec<QueueItem>, ToolError> {
    let mut items = Vec::with_capacity(raw.len());
    for (i, it) in raw.into_iter().enumerate() {
        let Some(title) = clean(Some(it.title), MAX_TITLE) else {
            return invalid(format!("{what}[{i}].title must not be empty"));
        };
        items.push(QueueItem {
            reference: clean(it.reference, 200),
            mode: clean(it.mode, 20).map(|m| m.to_lowercase()),
            title,
            url: clean(it.url, 500),
            agent: agent_id(it.agent)?,
            note: clean(it.note, MAX_NOTE),
            job: clean(it.job, 64),
        });
    }
    Ok(items)
}

/// Replaces one origin's queue; returns whether it changed (an event only then).
fn replace_queue(
    tx: &Transaction,
    origin: &str,
    items: &[QueueItem],
    ts: i64,
) -> Result<bool, ToolError> {
    let current: Vec<QueueItem> = {
        let mut stmt = tx.prepare(
            "SELECT ref, mode, title, url, agent, note FROM queue_items
             WHERE origin = ?1 ORDER BY position",
        )?;
        stmt.query_map([origin], |r| {
            Ok(QueueItem {
                reference: r.get(0)?,
                mode: r.get(1)?,
                title: r.get(2)?,
                url: r.get(3)?,
                agent: r.get(4)?,
                note: r.get(5)?,
                job: None,
            })
        })?
        .collect::<Result<_, _>>()?
    };
    let same = current.len() == items.len()
        && current.iter().zip(items).all(|(a, b)| {
            QueueItem {
                job: None,
                ..b.clone()
            } == *a
        });
    if same {
        return Ok(false);
    }
    tx.execute("DELETE FROM queue_items WHERE origin = ?1", [origin])?;
    for (pos, it) in items.iter().enumerate() {
        tx.execute(
            "INSERT INTO queue_items (origin, position, ref, mode, title, url, agent, note, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![origin, pos as i64, it.reference, it.mode, it.title, it.url, it.agent, it.note, ts],
        )?;
    }
    event(
        tx,
        ts,
        "queue_changed",
        None,
        json!({"origin": origin, "count": items.len()}),
    )?;
    Ok(true)
}

/// An agent id: what `[agents]` in the config is keyed by. Lower case, so `Susel` and
/// `susel` are one agent.
fn agent_id(raw: Option<String>) -> Result<Option<String>, ToolError> {
    let Some(a) = raw
        .map(|a| a.trim().to_lowercase())
        .filter(|a| !a.is_empty())
    else {
        return Ok(None);
    };
    if !crate::config::is_agent_id(&a) {
        return invalid(format!(
            "agent must be 1-32 characters a-z, 0-9, - or _, got {a:?}"
        ));
    }
    Ok(Some(a))
}

/// A run the reporter has going right now.
#[derive(Deserialize)]
struct SyncRun {
    job: String,
    title: String,
    source: Option<String>,
    agent: Option<String>,
    #[serde(rename = "ref")]
    reference: Option<String>,
    url: Option<String>,
    kind: Option<String>,
    note: Option<String>,
    started_at: Option<i64>,
}

/// A run that ended, with its outcome.
#[derive(Deserialize)]
struct SyncDone {
    job: String,
    outcome: String,
    summary: Option<String>,
    finished_at: Option<i64>,
    /// The rest describes a run the dashboard never saw running (it was off, say).
    title: Option<String>,
    source: Option<String>,
    agent: Option<String>,
    #[serde(rename = "ref")]
    reference: Option<String>,
    url: Option<String>,
    kind: Option<String>,
    started_at: Option<i64>,
}

#[derive(Deserialize)]
struct SyncArgs {
    origin: String,
    #[serde(default)]
    running: Vec<SyncRun>,
    #[serde(default)]
    queue: Vec<QueueItem>,
    #[serde(default)]
    finished: Vec<SyncDone>,
    /// Refs the reporter still works on or waits for. When given, its other refs leave
    /// "Needs you" (as `task_closed` does).
    open: Option<Vec<String>>,
}

fn source_of(s: Option<String>) -> Result<String, ToolError> {
    let s = s
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_else(|| "github".into());
    if !matches!(s.as_str(), "github" | "telegram" | "direct") {
        return invalid("source must be one of: github, telegram, direct");
    }
    Ok(s)
}

fn outcome_of(o: &str) -> Result<&'static str, ToolError> {
    match o.trim() {
        "done" => Ok("done"),
        "failed" => Ok("failed"),
        "skipped" => Ok("skipped"),
        _ => invalid("outcome must be done, failed or skipped"),
    }
}

/// Makes the dashboard show what one reporter (a gate script) has: its running runs,
/// its queue and how its runs ended. Its tasks are matched by `job`; whatever it no
/// longer lists as running is finished. Repeating a snapshot changes nothing, so the
/// reporter can send it whenever it likes, and one that was lost is made up for by
/// the next.
fn sync(tx: &Transaction, a: SyncArgs, ts: i64) -> Result<Value, ToolError> {
    let origin = a.origin.trim().to_lowercase();
    if !crate::config::is_agent_id(&origin) {
        return invalid("origin must be 1-32 characters a-z, 0-9, - or _");
    }
    for (name, n) in [
        ("running", a.running.len()),
        ("queue", a.queue.len()),
        ("finished", a.finished.len()),
        ("open", a.open.as_ref().map_or(0, Vec::len)),
    ] {
        if n > MAX_SYNC_ITEMS {
            return invalid(format!("{name} has {n} entries, at most {MAX_SYNC_ITEMS}"));
        }
    }
    let job_of = |j: &str, what: &str| match clean(Some(j.to_owned()), 64) {
        Some(j) => Ok(j),
        None => invalid(format!("{what}: job must not be empty")),
    };

    let mut running = std::collections::BTreeMap::new();
    for (i, r) in a.running.into_iter().enumerate() {
        let job = job_of(&r.job, &format!("running[{i}]"))?;
        let Some(title) = clean(Some(r.title), MAX_TITLE) else {
            return invalid(format!("running[{i}].title must not be empty"));
        };
        let row = (
            source_of(r.source)?,
            title,
            agent_id(r.agent)?,
            clean(r.reference, 200),
            clean(r.url, 500),
            clean(r.kind, 20).map(|k| k.to_lowercase()),
            clean(r.note, MAX_NOTE),
            r.started_at.filter(|t| *t > 0 && *t <= ts).unwrap_or(ts),
        );
        if running.insert(job.clone(), row).is_some() {
            return invalid(format!("running lists job {job} twice"));
        }
    }
    let mut finished = std::collections::BTreeMap::new();
    for (i, d) in a.finished.into_iter().enumerate() {
        let job = job_of(&d.job, &format!("finished[{i}]"))?;
        finished.insert(job, d);
    }
    let queue = clean_queue(a.queue, "queue")?;
    let requeued: std::collections::BTreeMap<String, Option<String>> = queue
        .iter()
        .filter_map(|q| q.job.clone().map(|j| (j, q.note.clone())))
        .collect();

    // The open tasks of this origin: update the ones still running, finish the rest.
    let open: Vec<(i64, String, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT id, job, started_at FROM tasks
             WHERE origin = ?1 AND status IN ('working', 'waiting_feedback') ORDER BY id",
        )?;
        stmt.query_map([&origin], |r| {
            Ok((
                r.get(0)?,
                r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                r.get(2)?,
            ))
        })?
        .collect::<Result<_, _>>()?
    };
    let (mut started, mut updated, mut ended, mut imported) = (0, 0, 0, 0);
    let mut seen = std::collections::BTreeSet::new();
    for (id, job, task_started) in open {
        if let Some((_, title, agent, reference, url, kind, note, _)) = running.get(&job)
            && seen.insert(job.clone())
        {
            let n = tx.execute(
                "UPDATE tasks SET title = ?1, agent = ?2, ref = ?3, url = ?4, kind = ?5, note = ?6,
                                  updated_at = ?7
                 WHERE id = ?8 AND NOT (title IS ?1 AND agent IS ?2 AND ref IS ?3 AND url IS ?4
                                        AND kind IS ?5 AND note IS ?6)",
                params![title, agent, reference, url, kind, note, ts, id],
            )?;
            if n > 0 {
                event(tx, ts, "task_updated", Some(id), json!({"origin": origin}))?;
                updated += 1;
            }
            continue;
        }
        let (outcome, summary, at) = match finished.get(&job) {
            Some(d) => (
                outcome_of(&d.outcome)?,
                clean(d.summary.clone(), MAX_NOTE),
                d.finished_at.unwrap_or(ts),
            ),
            None => (
                "failed",
                Some(match requeued.get(&job) {
                    Some(Some(note)) => format!("ended without a result; {note}"),
                    Some(None) => "ended without a result; queued again".to_owned(),
                    None => "ended without a result".to_owned(),
                }),
                ts,
            ),
        };
        // Never before the task started or after now, whatever the reporter's clock says.
        let at = at.clamp(task_started.min(ts), ts);
        finish(tx, id, outcome, summary, None, false, at)?;
        ended += 1;
    }
    for (job, (source, title, agent, reference, url, kind, note, at)) in &running {
        if seen.contains(job) {
            continue;
        }
        tx.execute(
            "INSERT INTO tasks (source, kind, title, ref, url, agent, origin, job, note, status,
                                created_at, started_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'working', ?10, ?11, ?10)",
            params![
                source, kind, title, reference, url, agent, origin, job, note, ts, at
            ],
        )?;
        let id = tx.last_insert_rowid();
        event(
            tx,
            ts,
            "task_started",
            Some(id),
            json!({"source": source, "origin": origin}),
        )?;
        started += 1;
    }
    // Runs that ended while nobody was looking: recorded once, without waking anyone.
    for (job, d) in finished {
        if running.contains_key(&job) {
            continue;
        }
        let known: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM tasks WHERE origin = ?1 AND job = ?2)",
            params![origin, job],
            |r| r.get(0),
        )?;
        let Some(title) = clean(d.title.clone(), MAX_TITLE) else {
            continue;
        };
        if known {
            continue;
        }
        let outcome = outcome_of(&d.outcome)?;
        let at = d.finished_at.filter(|t| *t > 0 && *t <= ts).unwrap_or(ts);
        let begun = d.started_at.filter(|t| *t > 0 && *t <= at).unwrap_or(at);
        tx.execute(
            "INSERT INTO tasks (source, kind, title, ref, url, agent, origin, job, status, summary,
                                created_at, started_at, updated_at, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)",
            params![
                source_of(d.source)?,
                clean(d.kind, 20).map(|k| k.to_lowercase()),
                title,
                clean(d.reference, 200),
                clean(d.url, 500),
                agent_id(d.agent)?,
                origin,
                job,
                outcome,
                clean(d.summary, MAX_NOTE),
                ts,
                begun,
                at
            ],
        )?;
        let id = tx.last_insert_rowid();
        event(
            tx,
            ts,
            "task_imported",
            Some(id),
            json!({"outcome": outcome, "origin": origin}),
        )?;
        imported += 1;
    }
    let queue_changed = replace_queue(tx, &origin, &queue, ts)?;

    let mut closed = 0;
    if let Some(list) = a.open {
        let mut keep: std::collections::BTreeSet<String> = list
            .into_iter()
            .filter_map(|r| clean(Some(r), 200))
            .collect();
        keep.extend(running.values().filter_map(|r| r.3.clone()));
        keep.extend(queue.iter().filter_map(|q| q.reference.clone()));
        let refs: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT DISTINCT ref FROM tasks WHERE origin = ?1 AND ref IS NOT NULL
                 AND closed_at IS NULL AND status NOT IN ('working', 'waiting_feedback')",
            )?;
            stmt.query_map([&origin], |r| r.get(0))?
                .collect::<Result<_, _>>()?
        };
        for r in refs.into_iter().filter(|r| !keep.contains(r)) {
            tx.execute(
                "UPDATE tasks SET closed_at = ?1 WHERE origin = ?2 AND ref = ?3 AND closed_at IS NULL
                 AND status NOT IN ('working', 'waiting_feedback')",
                params![ts, origin, r],
            )?;
            event(
                tx,
                ts,
                "task_closed",
                None,
                json!({"ref": r, "origin": origin}),
            )?;
            closed += 1;
        }
    }
    Ok(json!({
        "started": started,
        "updated": updated,
        "finished": ended,
        "imported": imported,
        "closed": closed,
        "queue_changed": queue_changed,
        "queued": queue.len(),
    }))
}

#[derive(Deserialize)]
struct ClosedArgs {
    #[serde(rename = "ref")]
    reference: String,
}

fn task_closed(tx: &Transaction, a: ClosedArgs, ts: i64) -> Result<Value, ToolError> {
    let r = a.reference.trim();
    if r.is_empty() {
        return invalid("ref must not be empty");
    }
    let n = tx.execute(
        "UPDATE tasks SET closed_at = ?1 WHERE ref = ?2 AND closed_at IS NULL",
        params![ts, r],
    )?;
    tx.execute("DELETE FROM queue_items WHERE ref = ?1", [r])?;
    if n > 0 {
        event(tx, ts, "task_closed", None, json!({"ref": r}))?;
    }
    Ok(json!({"closed": n}))
}

#[derive(Deserialize)]
struct DisplayOffArgs {
    until: Option<String>,
}

fn display_off(
    tx: &Transaction,
    schedule: &Schedule,
    a: DisplayOffArgs,
    ts: i64,
) -> Result<Value, ToolError> {
    let until = match a.until.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(s) => {
            let t = parse_time(s)?;
            if t <= ts {
                return invalid(format!("until ({s}) is in the past"));
            }
            Some(t)
        }
    };
    let stored = read_display(tx)?;
    if stored.mode == Mode::Vacation {
        // Vacation holds until display_on.
        return Ok(display_reply(&stored, schedule, ts, false));
    }
    set_display(tx, schedule, Mode::Off, until, ts)
}

/// Stores the owner's request (and an event) and describes the result. `changed` says
/// whether the monitor switches now.
fn set_display(
    tx: &Transaction,
    schedule: &Schedule,
    mode: Mode,
    until: Option<i64>,
    ts: i64,
) -> Result<Value, ToolError> {
    let before = wants_off(&read_display(tx)?, schedule, ts);
    let next = Request {
        mode,
        since: ts,
        until,
    };
    write_display(tx, &next)?;
    let changed = wants_off(&next, schedule, ts) != before;
    let kind = format!("display_{}", mode.as_str());
    event(tx, ts, &kind, None, json!({"until": until}))?;
    Ok(display_reply(&next, schedule, ts, changed))
}

fn display_reply(req: &Request, schedule: &Schedule, ts: i64, changed: bool) -> Value {
    let off = wants_off(req, schedule, ts);
    json!({
        "display": if off { "off" } else { "on" },
        "until": next_change(req, schedule, ts).map(local_time),
        "vacation": req.mode == Mode::Vacation,
        "changed": changed,
    })
}

/// RFC 3339, or a date and time without an offset in the host's local time zone.
fn parse_time(s: &str) -> Result<i64, ToolError> {
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(s) {
        return Ok(t.timestamp());
    }
    const LOCAL: &[&str] = &[
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ];
    for f in LOCAL {
        if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(s, f)
            && let Some(t) = naive.and_local_timezone(chrono::Local).earliest()
        {
            return Ok(t.timestamp());
        }
    }
    invalid(format!(
        "until ({s}) must be a date and time like 2026-11-04T07:00:00+01:00"
    ))
}

fn local_time(ts: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|t| t.to_rfc3339())
        .unwrap_or_else(|| ts.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        Store::open_in_memory().unwrap()
    }

    fn ok(s: &mut Store, name: &str, args: Value) -> Value {
        call_at(s, name, args, 1000).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn err(s: &mut Store, name: &str, args: Value) -> String {
        call_at(s, name, args, 1000).unwrap_err().to_string()
    }

    fn status(s: &Store, id: i64) -> String {
        s.conn
            .query_row("SELECT status FROM tasks WHERE id = ?1", [id], |r| r.get(0))
            .unwrap()
    }

    fn task(s: &Store, id: i64) -> (String, Option<String>, Option<String>, Option<i64>) {
        s.conn
            .query_row(
                "SELECT status, agent, summary, finished_at FROM tasks WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap()
    }

    fn sync_at(s: &mut Store, ts: i64, args: Value) -> Value {
        call_at(s, "sync", args, ts).unwrap_or_else(|e| panic!("sync: {e}"))
    }

    fn ids(s: &Store, origin: &str) -> Vec<i64> {
        let mut stmt = s
            .conn
            .prepare("SELECT id FROM tasks WHERE origin = ?1 ORDER BY id")
            .unwrap();
        stmt.query_map([origin], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn start_and_queue_carry_the_agent() {
        let mut s = store();
        let id = ok(
            &mut s,
            "task_start",
            json!({"source": "github", "title": "x", "ref": "o/r#1", "agent": " Susel "}),
        )["id"]
            .as_i64()
            .unwrap();
        assert_eq!(task(&s, id).1.as_deref(), Some("susel"));
        assert!(
            err(
                &mut s,
                "task_start",
                json!({"source": "github", "title": "x", "agent": "../etc"})
            )
            .contains("agent must be")
        );
        ok(
            &mut s,
            "queue_set",
            json!({"items": [{"title": "q", "agent": "adam", "note": "retry at 14:32"}]}),
        );
        let q = s.queue().unwrap();
        assert_eq!(q[0].agent.as_deref(), Some("adam"));
        assert_eq!(q[0].note.as_deref(), Some("retry at 14:32"));
    }

    #[test]
    fn sync_starts_updates_and_finishes_runs() {
        let mut s = store();
        let run = |job: &str, agent: &str, r: &str| {
            json!({"job": job, "agent": agent, "ref": r, "title": format!("Item {r}"),
                   "url": format!("https://github.com/o/r/issues/{}", &r[4..]), "kind": "work",
                   "started_at": 900})
        };
        let r = sync_at(
            &mut s,
            1000,
            json!({"origin": "flow", "running": [run("a1", "susel", "o/r#1"), run("b2", "zygfryd", "o/r#2")]}),
        );
        assert_eq!(
            (r["started"].as_i64(), r["finished"].as_i64()),
            (Some(2), Some(0))
        );
        let both = ids(&s, "flow");
        let [a, _] = both[..] else { panic!("{both:?}") };
        assert_eq!(task(&s, a).0, "working");
        let started: i64 = s
            .conn
            .query_row("SELECT started_at FROM tasks WHERE id = ?1", [a], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(started, 900, "the reporter's start time");
        // The same snapshot again changes nothing.
        let r = sync_at(
            &mut s,
            1010,
            json!({"origin": "flow", "running": [run("a1", "susel", "o/r#1"), run("b2", "zygfryd", "o/r#2")]}),
        );
        assert_eq!(
            (
                r["started"].as_i64(),
                r["updated"].as_i64(),
                r["finished"].as_i64()
            ),
            (Some(0), Some(0), Some(0))
        );
        let events = s.last_event_id().unwrap();
        // a1 ends done, b2 gets a note, c3 starts.
        let r = sync_at(
            &mut s,
            1100,
            json!({"origin": "flow",
                   "running": [{"job": "b2", "agent": "zygfryd", "ref": "o/r#2", "title": "Item o/r#2",
                                "url": "https://github.com/o/r/issues/2", "kind": "work", "started_at": 900,
                                "note": "attempt 2"},
                               run("c3", "adam", "o/r#3")],
                   "finished": [{"job": "a1", "outcome": "done", "summary": "PR #9 is up", "finished_at": 1090}]}),
        );
        assert_eq!(
            (
                r["started"].as_i64(),
                r["updated"].as_i64(),
                r["finished"].as_i64()
            ),
            (Some(1), Some(1), Some(1))
        );
        assert_eq!(
            task(&s, a),
            (
                "done".into(),
                Some("susel".into()),
                Some("PR #9 is up".into()),
                Some(1090)
            )
        );
        assert!(
            s.event_kinds_since(events)
                .unwrap()
                .contains(&"task_finished".to_owned())
        );
        let running = s.running().unwrap();
        assert_eq!(
            running
                .iter()
                .map(|t| t.agent.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["zygfryd", "adam"]
        );
        assert_eq!(running[0].note.as_deref(), Some("attempt 2"));
        // Everything ends: c3 has no outcome (its run died), b2 went back into the queue.
        sync_at(
            &mut s,
            1200,
            json!({"origin": "flow",
                   "queue": [{"job": "b2", "agent": "zygfryd", "ref": "o/r#2", "title": "Item o/r#2",
                              "note": "retry at 14:32"}]}),
        );
        let ended: Vec<_> = ids(&s, "flow").into_iter().map(|id| task(&s, id)).collect();
        assert_eq!(ended[1].0, "failed");
        assert_eq!(
            ended[1].2.as_deref(),
            Some("ended without a result; retry at 14:32")
        );
        assert_eq!(ended[2].2.as_deref(), Some("ended without a result"));
        assert!(s.running().unwrap().is_empty());
        assert_eq!(s.queue().unwrap()[0].agent.as_deref(), Some("zygfryd"));
        // The retry of b2 runs again under the same job: a new task.
        sync_at(
            &mut s,
            1300,
            json!({"origin": "flow", "running": [run("b2", "zygfryd", "o/r#2")]}),
        );
        assert_eq!(ids(&s, "flow").len(), 4);
        assert_eq!(s.running().unwrap().len(), 1);
        assert!(s.queue().unwrap().is_empty());
    }

    #[test]
    fn sync_records_unseen_runs_once_and_leaves_others_alone() {
        let mut s = store();
        let other = ok(
            &mut s,
            "task_start",
            json!({"source": "telegram", "title": "chat"}),
        )["id"]
            .as_i64()
            .unwrap();
        ok(&mut s, "queue_set", json!({"items": [{"title": "plain"}]}));
        sync_at(
            &mut s,
            1000,
            json!({"origin": "alice", "running": [{"job": "r@v1#1", "agent": "alice", "title": "Announce r v1"}],
                   "queue": [{"agent": "alice", "title": "Announce r v2"}]}),
        );
        let finished = json!({"origin": "flow", "finished": [
            {"job": "x", "outcome": "done", "title": "Old", "agent": "adam", "ref": "o/r#5",
             "started_at": 100, "finished_at": 200},
            {"job": "y", "outcome": "failed", "summary": "no title: skipped"}]});
        let events = s.last_event_id().unwrap();
        assert_eq!(sync_at(&mut s, 1000, finished.clone())["imported"], 1);
        assert_eq!(sync_at(&mut s, 1010, finished)["imported"], 0, "only once");
        assert_eq!(
            s.event_kinds_since(events).unwrap(),
            ["task_imported"],
            "an import wakes nobody"
        );
        let x = ids(&s, "flow")[0];
        assert_eq!(
            task(&s, x),
            ("done".into(), Some("adam".into()), None, Some(200))
        );
        // Other origins and plain tasks are untouched by flow's syncs.
        assert_eq!(task(&s, other).0, "working");
        assert_eq!(s.running().unwrap().len(), 2);
        let q: Vec<_> = s.queue().unwrap().into_iter().map(|q| q.title).collect();
        assert_eq!(q, ["plain", "Announce r v2"], "'' first, then by origin");
        // An empty alice snapshot finishes its run and empties its queue only.
        sync_at(&mut s, 1100, json!({"origin": "alice"}));
        assert_eq!(s.running().unwrap().len(), 1);
        assert_eq!(s.queue().unwrap().len(), 1);
    }

    #[test]
    fn sync_open_list_closes_the_rest() {
        let mut s = store();
        for (job, r, outcome) in [("a", "o/r#1", "failed"), ("b", "o/r#2", "failed")] {
            sync_at(
                &mut s,
                1000,
                json!({"origin": "flow", "running": [{"job": job, "ref": r, "title": r}]}),
            );
            sync_at(
                &mut s,
                1001,
                json!({"origin": "flow", "finished": [{"job": job, "outcome": outcome}]}),
            );
        }
        assert_eq!(s.needs_you().unwrap().len(), 2);
        // Without `open` nothing is closed.
        sync_at(&mut s, 1002, json!({"origin": "flow"}));
        assert_eq!(s.needs_you().unwrap().len(), 2);
        let r = sync_at(&mut s, 1003, json!({"origin": "flow", "open": ["o/r#2"]}));
        assert_eq!(r["closed"], 1);
        let left: Vec<_> = s
            .needs_you()
            .unwrap()
            .into_iter()
            .map(|n| n.task.reference.unwrap())
            .collect();
        assert_eq!(left, ["o/r#2"]);
    }

    #[test]
    fn sync_validation() {
        let mut s = store();
        assert!(err(&mut s, "sync", json!({"origin": "Bad origin"})).contains("origin must be"));
        assert!(err(&mut s, "sync", json!({})).contains("missing field `origin`"));
        assert!(
            err(
                &mut s,
                "sync",
                json!({"origin": "f", "running": [{"job": "a", "title": "t"}, {"job": "a", "title": "u"}]})
            )
            .contains("twice")
        );
        assert!(
            err(
                &mut s,
                "sync",
                json!({"origin": "f", "running": [{"job": " ", "title": "t"}]})
            )
            .contains("job must not be empty")
        );
        assert!(
            err(
                &mut s,
                "sync",
                json!({"origin": "f", "running": [{"job": "a", "title": "t", "source": "email"}]})
            )
            .contains("source must be")
        );
        let many: Vec<_> = (0..=MAX_SYNC_ITEMS)
            .map(|i| json!({"title": format!("q{i}")}))
            .collect();
        assert!(err(&mut s, "sync", json!({"origin": "f", "queue": many})).contains("at most"));
        sync_at(
            &mut s,
            1000,
            json!({"origin": "f", "running": [{"job": "a", "title": "t"}]}),
        );
        assert!(
            err(
                &mut s,
                "sync",
                json!({"origin": "f", "finished": [{"job": "a", "outcome": "meh"}]})
            )
            .contains("outcome must be")
        );
        assert_eq!(
            s.running().unwrap().len(),
            1,
            "a refused sync changes nothing"
        );
    }

    #[test]
    fn start_update_finish_lifecycle() {
        let mut s = store();
        let id = ok(
            &mut s,
            "task_start",
            json!({"source": "telegram", "title": "  Fix   the\nbuild "}),
        )["id"]
            .as_i64()
            .unwrap();
        let title: String = s
            .conn
            .query_row("SELECT title FROM tasks WHERE id=?1", [id], |r| r.get(0))
            .unwrap();
        assert_eq!(title, "Fix the build");
        ok(
            &mut s,
            "task_update",
            json!({"id": id, "status": "waiting_feedback", "note": "Which branch?"}),
        );
        assert_eq!(status(&s, id), "waiting_feedback");
        ok(
            &mut s,
            "task_update",
            json!({"id": id, "status": "working"}),
        );
        ok(
            &mut s,
            "task_finish",
            json!({"id": id, "outcome": "done", "summary": "answered"}),
        );
        assert_eq!(status(&s, id), "done");
        assert!(
            err(&mut s, "task_finish", json!({"id": id, "outcome": "done"}))
                .contains("already finished")
        );
        let kinds = s.event_kinds_since(0).unwrap();
        assert_eq!(
            kinds,
            [
                "task_started",
                "feedback_needed",
                "task_updated",
                "task_finished"
            ]
        );
    }

    #[test]
    fn github_start_is_idempotent_per_ref_and_dequeues() {
        let mut s = store();
        ok(
            &mut s,
            "queue_set",
            json!({"items": [
                {"ref": "o/r#1", "mode": "new", "title": "One"},
                {"ref": "o/r#2", "mode": "new", "title": "Two"}
            ]}),
        );
        let a = ok(
            &mut s,
            "task_start",
            json!({"source": "github", "title": "One", "ref": "o/r#1", "cron_job_id": "job1"}),
        );
        let b = ok(
            &mut s,
            "task_start",
            json!({"source": "github", "title": "One again", "ref": "o/r#1"}),
        );
        assert_eq!(a["id"], b["id"]);
        assert_eq!(b["existing"], true);
        let queued: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM queue_items", [], |r| r.get(0))
            .unwrap();
        assert_eq!(queued, 1);
    }

    #[test]
    fn ref_resolves_to_newest_unfinished_task() {
        let mut s = store();
        let first = ok(
            &mut s,
            "task_start",
            json!({"source": "github", "title": "new", "ref": "o/r#5"}),
        )["id"]
            .as_i64()
            .unwrap();
        ok(
            &mut s,
            "task_finish",
            json!({"ref": "o/r#5", "outcome": "done", "pr_url": "https://github.com/o/r/pull/9"}),
        );
        assert_eq!(status(&s, first), "done");
        let second = ok(
            &mut s,
            "task_start",
            json!({"source": "github", "title": "update", "ref": "o/r#5", "kind": "update"}),
        )["id"]
            .as_i64()
            .unwrap();
        assert_ne!(first, second);
        ok(
            &mut s,
            "task_finish",
            json!({"ref": "o/r#5", "outcome": "failed"}),
        );
        assert_eq!(status(&s, second), "failed");
        assert!(
            err(
                &mut s,
                "task_finish",
                json!({"ref": "o/r#5", "outcome": "done"})
            )
            .contains("no unfinished task")
        );
    }

    #[test]
    fn unchanged_queue_records_no_event() {
        let mut s = store();
        let items = json!({"items": [{"ref": "o/r#1", "title": "One"}]});
        assert_eq!(ok(&mut s, "queue_set", items.clone())["changed"], true);
        assert_eq!(ok(&mut s, "queue_set", items)["changed"], false);
        assert_eq!(s.event_kinds_since(0).unwrap(), ["queue_changed"]);
        assert_eq!(
            ok(&mut s, "queue_set", json!({"items": []}))["changed"],
            true
        );
    }

    #[test]
    fn closed_marks_tasks_and_dequeues() {
        let mut s = store();
        ok(
            &mut s,
            "task_start",
            json!({"source": "github", "title": "x", "ref": "o/r#7"}),
        );
        ok(
            &mut s,
            "task_finish",
            json!({"ref": "o/r#7", "outcome": "done"}),
        );
        assert_eq!(
            ok(&mut s, "task_closed", json!({"ref": "o/r#7"}))["closed"],
            1
        );
        assert_eq!(
            ok(&mut s, "task_closed", json!({"ref": "o/r#7"}))["closed"],
            0
        );
    }

    #[test]
    fn validation_errors_are_clear() {
        let mut s = store();
        assert!(
            err(
                &mut s,
                "task_start",
                json!({"source": "email", "title": "x"})
            )
            .contains("source must be")
        );
        assert!(
            err(
                &mut s,
                "task_start",
                json!({"source": "direct", "title": "   "})
            )
            .contains("title must not be empty")
        );
        assert!(
            err(&mut s, "task_start", json!({"title": "x"})).contains("missing field `source`")
        );
        assert!(
            err(&mut s, "task_update", json!({"status": "working"})).contains("either id or ref")
        );
        assert!(
            err(
                &mut s,
                "task_update",
                json!({"id": 99, "status": "working"})
            )
            .contains("no task with id 99")
        );
        assert!(
            err(
                &mut s,
                "task_update",
                json!({"id": 1, "status": "sleeping"})
            )
            .contains("status must be")
        );
        assert!(err(&mut s, "nope", json!({})).contains("unknown tool"));
        assert!(err(&mut s, "task_start", json!([1, 2])).contains("JSON object"));
    }

    fn display(s: &Store) -> Request {
        read_display(&s.conn).unwrap()
    }

    #[test]
    fn display_off_and_on_without_a_schedule() {
        let mut s = store();
        let r = ok(&mut s, "display_off", json!({}));
        assert_eq!(
            r,
            json!({"display": "off", "until": null, "vacation": false, "changed": true})
        );
        assert_eq!(display(&s).mode, Mode::Off);
        // Repeating it switches nothing.
        assert_eq!(ok(&mut s, "display_off", json!({}))["changed"], false);

        let r = ok(
            &mut s,
            "display_off",
            json!({"until": "1970-01-01T02:00:00+01:00"}),
        );
        assert_eq!(r["changed"], false, "it was already off");
        assert_eq!(display(&s).until, Some(3600));
        let shown = chrono::DateTime::parse_from_rfc3339(r["until"].as_str().unwrap()).unwrap();
        assert_eq!(shown.timestamp(), 3600);

        assert_eq!(
            ok(&mut s, "display_on", json!({})),
            json!({"display": "on", "until": null, "vacation": false, "changed": true})
        );
        assert_eq!(ok(&mut s, "display_on", json!({}))["changed"], false);
        assert_eq!(
            s.event_kinds_since(0).unwrap(),
            [
                "display_off",
                "display_off",
                "display_off",
                "display_on",
                "display_on"
            ]
        );

        // Once `until` has passed the monitor is on: display_on switches nothing.
        ok(
            &mut s,
            "display_off",
            json!({"until": "1970-01-01T02:00:00+01:00"}),
        );
        let r = call_at(&mut s, "display_on", json!({}), 5000).unwrap();
        assert_eq!(r["changed"], false);
        // Still a newer request: the dashboard applies it again (a dark monitor wakes).
        assert_eq!(display(&s).since, 5000);
    }

    /// 2030-01-`day` `hh`:00 in the local time zone.
    fn local(day: u32, hh: u32) -> i64 {
        chrono::NaiveDate::from_ymd_opt(2030, 1, day)
            .unwrap()
            .and_hms_opt(hh, 0, 0)
            .unwrap()
            .and_local_timezone(chrono::Local)
            .earliest()
            .unwrap()
            .timestamp()
    }

    #[test]
    fn display_tools_follow_the_schedule_and_vacation() {
        let mut s = store();
        let nightly = Monitor {
            schedule: Schedule {
                off_at: chrono::NaiveTime::from_hms_opt(23, 0, 0),
                on_at: chrono::NaiveTime::from_hms_opt(9, 0, 0),
            },
            ..Monitor::default()
        };
        let mut at = |name: &str, args: Value, ts: i64| {
            call_with(&mut s, &nightly, name, args, ts).unwrap_or_else(|e| panic!("{name}: {e}"))
        };
        let until = |r: &Value| {
            r["until"]
                .as_str()
                .map(|u| chrono::DateTime::parse_from_rfc3339(u).unwrap().timestamp())
        };

        // Awake at night: on, until the next night's switch.
        let r = at("display_on", json!({}), local(10, 1));
        assert_eq!(
            (r["display"].as_str(), r["changed"].as_bool()),
            (Some("on"), Some(true))
        );
        assert_eq!(until(&r), Some(local(10, 23)));
        // Off in the morning: back on at 09:00.
        let r = at("display_off", json!({}), local(11, 8));
        assert_eq!(until(&r), Some(local(11, 9)));
        // Vacation: off with no end, and display_off doesn't end it.
        let r = at("display_vacation", json!({}), local(11, 12));
        assert_eq!(r["vacation"], true);
        assert_eq!(r["changed"], true);
        assert_eq!(until(&r), None);
        let r = at(
            "display_off",
            json!({"until": "2030-01-20T10:00:00Z"}),
            local(12, 12),
        );
        assert_eq!(
            (r["vacation"].as_bool(), r["changed"].as_bool()),
            (Some(true), Some(false))
        );
        assert_eq!(display(&s).mode, Mode::Vacation);
    }

    #[test]
    fn display_tools_change_nothing_while_the_monitor_is_left_alone() {
        let mut s = store();
        let left_alone = Monitor {
            enabled: false,
            ..Monitor::default()
        };
        for (name, args) in [
            ("display_off", json!({})),
            ("display_off", json!({"until": "2030-01-20T10:00:00Z"})),
            ("display_on", json!({})),
            ("display_vacation", json!({})),
        ] {
            let e = call_with(&mut s, &left_alone, name, args, 1000).unwrap_err();
            assert!(matches!(e, ToolError::Invalid(_)), "{name}: exit status 2");
            assert!(e.to_string().contains("enabled = false"), "{name}: {e}");
        }
        assert_eq!(display(&s), Request::default(), "no request stored");
        assert!(s.event_kinds_since(0).unwrap().is_empty(), "no events");
        // The other tools work as before.
        let r = call_with(
            &mut s,
            &left_alone,
            "task_start",
            json!({"source": "telegram", "title": "x"}),
            1000,
        );
        assert_eq!(r.unwrap()["id"], 1);
        assert!(
            call_with(&mut s, &left_alone, "nope", json!({}), 1000)
                .unwrap_err()
                .to_string()
                .contains("unknown tool")
        );
    }

    #[test]
    fn display_off_until_validation() {
        let mut s = store();
        assert!(
            err(
                &mut s,
                "display_off",
                json!({"until": "1970-01-01T00:10:00Z"})
            )
            .contains("in the past")
        );
        assert!(
            err(&mut s, "display_off", json!({"until": "tomorrow morning"}))
                .contains("must be a date and time")
        );
        // Blank means no end time; a local time without an offset is accepted.
        assert_eq!(
            ok(&mut s, "display_off", json!({"until": " "}))["until"],
            Value::Null
        );
        assert!(parse_time("2030-01-02T07:00").is_ok());
        assert!(parse_time("2030-01-02 07:00:00").is_ok());
        assert_eq!(parse_time("2030-01-02T07:00:00Z").unwrap(), 1_893_567_600);
    }

    #[test]
    fn long_titles_are_truncated() {
        let mut s = store();
        let id = ok(
            &mut s,
            "task_start",
            json!({"source": "direct", "title": "x".repeat(1000)}),
        )["id"]
            .as_i64()
            .unwrap();
        let title: String = s
            .conn
            .query_row("SELECT title FROM tasks WHERE id=?1", [id], |r| r.get(0))
            .unwrap();
        assert_eq!(title.chars().count(), MAX_TITLE);
        assert!(title.ends_with('…'));
    }
}
