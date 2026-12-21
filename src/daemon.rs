use crate::config::Config;
use crate::db;
use crate::snap;
use anyhow::{Context, Result};
use notify::{Event, EventKind, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Debounce window: coalesce a burst of editor saves into one snapshot.
const DEBOUNCE: Duration = Duration::from_millis(300);

pub fn run(_foreground: bool) -> Result<()> {
    let cfg = Config::load_or_default()?;
    let db_path = cfg.resolved_db_path();
    let conn = db::open(&db_path)?;
    let db_canon = std::fs::canonicalize(&db_path).ok();

    let watches = if cfg.watches.is_empty() {
        db::list_watches(&conn)?
    } else {
        cfg.watches.clone()
    };
    if watches.is_empty() {
        anyhow::bail!("no watched paths (run `dotwatch init <path>` first)");
    }

    let (tx, rx) = channel::<notify::Result<Event>>();
    let mut watcher = notify::recommended_watcher(tx).context("create filesystem watcher")?;

    let mut watched_roots: Vec<String> = Vec::new();
    for watch in &watches {
        let pb = PathBuf::from(watch);
        if !pb.exists() {
            eprintln!("warning: skipping missing path {watch}");
            continue;
        }
        let mode = if pb.is_dir() {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        };
        watcher
            .watch(&pb, mode)
            .with_context(|| format!("watch {watch}"))?;
        watched_roots.push(watch.clone());
        eprintln!("watching {watch}");
    }

    // Take an initial snapshot of every file so there is a baseline.
    for watch in &watched_roots {
        let pb = PathBuf::from(watch);
        if pb.is_file() {
            let _ = capture(&conn, watch, "initial");
        } else if pb.is_dir() {
            let mut files = Vec::new();
            collect_files(&pb, &mut files)?;
            for file in files {
                let path_str = file.to_string_lossy();
                if !is_ignored(&path_str, db_canon.as_deref()) {
                    let _ = capture(&conn, &path_str, "initial");
                }
            }
        }
    }

    eprintln!("dotwatch daemon started ({} root(s))", watched_roots.len());

    // Pending changes: path -> (event kind, due time)
    let mut pending: HashMap<String, (EventKind, Instant)> = HashMap::new();

    loop {
        let timeout = pending
            .values()
            .map(|(_, due)| due.saturating_duration_since(Instant::now()))
            .min()
            .unwrap_or(Duration::from_secs(3600));

        match rx.recv_timeout(timeout) {
            Ok(Ok(event)) => {
                let kind = event.kind;
                if !is_relevant(&kind) {
                    continue;
                }
                for path in event.paths {
                    let path_str = path.to_string_lossy().into_owned();
                    if !under_roots(&path_str, &watched_roots) {
                        continue;
                    }
                    if is_ignored(&path_str, db_canon.as_deref()) {
                        continue;
                    }
                    if path.is_dir() {
                        continue;
                    }
                    pending.insert(path_str, (kind.clone(), Instant::now() + DEBOUNCE));
                }
            }
            Ok(Err(err)) => eprintln!("watch error: {err}"),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                anyhow::bail!("watcher channel disconnected");
            }
        }

        let now = Instant::now();
        let due: Vec<String> = pending
            .iter()
            .filter(|(_, (_, due))| *due <= now)
            .map(|(p, _)| p.clone())
            .collect();
        for path_str in due {
            if let Some((kind, _)) = pending.remove(&path_str) {
                let event_kind = classify(&kind);
                let pb = Path::new(&path_str);
                if pb.exists() {
                    if let Err(err) = capture(&conn, &path_str, event_kind) {
                        eprintln!("failed to snapshot {path_str}: {err:#}");
                    }
                } else if let Err(err) = capture_deleted(&conn, &path_str) {
                    eprintln!("failed to record deletion of {path_str}: {err:#}");
                }
            }
        }
    }
}

fn is_relevant(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
    )
}

fn classify(kind: &EventKind) -> &'static str {
    match kind {
        EventKind::Create(_) => "created",
        EventKind::Remove(_) => "deleted",
        _ => "modified",
    }
}

fn under_roots(path: &str, roots: &[String]) -> bool {
    roots
        .iter()
        .any(|root| path == root || path.starts_with(&format!("{root}/")))
}

/// Skip our own backups, editor swap/temp files, the database and `.git` internals.
fn is_ignored(path: &str, db_canon: Option<&Path>) -> bool {
    if snap::is_ignored_name(path) {
        return true;
    }
    match db_canon {
        Some(db) => {
            let db_str = db.to_string_lossy();
            path == db_str
                || path == format!("{db_str}-wal")
                || path == format!("{db_str}-shm")
        }
        None => false,
    }
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let path = entry.path();
        if file_type.is_dir() {
            if path.file_name().map(|n| n == ".git").unwrap_or(false) {
                continue;
            }
            collect_files(&path, out)?;
        } else if file_type.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

/// Read a file, compress it and insert a snapshot unless it matches the last one.
fn capture(conn: &rusqlite::Connection, path_str: &str, event_kind: &str) -> Result<bool> {
    let bytes = std::fs::read(path_str)?;
    let sha = snap::sha256_hex(&bytes);

    if let Some(last) = db::last_snapshot(conn, path_str)? {
        if last.sha256 == sha && last.event_kind != "deleted" {
            return Ok(false);
        }
    }

    let compressed = snap::compress(&bytes)?;
    let id = db::insert_snapshot(
        conn,
        path_str,
        &sha,
        bytes.len() as i64,
        event_kind,
        &compressed,
        chrono::Local::now().timestamp(),
    )?;
    eprintln!("snapshot #{id} {event_kind} {path_str} ({} bytes)", bytes.len());
    Ok(true)
}

fn capture_deleted(conn: &rusqlite::Connection, path_str: &str) -> Result<()> {
    if let Some(last) = db::last_snapshot(conn, path_str)? {
        if last.event_kind == "deleted" {
            return Ok(());
        }
    }
    let compressed = snap::compress(&[])?;
    let id = db::insert_snapshot(
        conn,
        path_str,
        &snap::sha256_hex(&[]),
        0,
        "deleted",
        &compressed,
        chrono::Local::now().timestamp(),
    )?;
    eprintln!("snapshot #{id} deleted {path_str}");
    Ok(())
}
