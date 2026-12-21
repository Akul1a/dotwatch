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
    let globs = snap::compile_globs(&cfg.ignore);
    let max_per_file = cfg.max_snapshots_per_file.max(1) as i64;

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
        if pb.is_file() {
            if is_ignored(watch, globs.as_ref(), db_canon.as_deref()) {
                eprintln!("warning: ignoring watched path matching ignore patterns: {watch}");
                continue;
            }
            watcher
                .watch(&pb, RecursiveMode::NonRecursive)
                .with_context(|| format!("watch {watch}"))?;
        } else {
            // Non-recursive per directory: ignored subtrees never get an inotify watch.
            add_dir_watches(&mut watcher, &pb, globs.as_ref(), db_canon.as_deref())?;
        }
        watched_roots.push(watch.clone());
        eprintln!("watching {watch}");
    }

    // Take an initial snapshot of every file so there is a baseline.
    for watch in &watched_roots {
        let pb = PathBuf::from(watch);
        if pb.is_file() {
            let _ = capture(&conn, watch, "initial", max_per_file);
        } else if pb.is_dir() {
            for file in walk_files(&pb, globs.as_ref()) {
                let path_str = file.to_string_lossy().into_owned();
                if !is_ignored(&path_str, globs.as_ref(), db_canon.as_deref()) {
                    let _ = capture(&conn, &path_str, "initial", max_per_file);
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
                    if is_ignored(&path_str, globs.as_ref(), db_canon.as_deref()) {
                        continue;
                    }
                    if path.is_dir() {
                        // A new directory appeared: pick up watches and baseline
                        // snapshots for its non-ignored contents.
                        if matches!(kind, EventKind::Create(_)) {
                            let _ = add_dir_watches(
                                &mut watcher,
                                &path,
                                globs.as_ref(),
                                db_canon.as_deref(),
                            );
                            for file in walk_files(&path, globs.as_ref()) {
                                let file_str = file.to_string_lossy().into_owned();
                                if !is_ignored(&file_str, globs.as_ref(), db_canon.as_deref()) {
                                    let _ = capture(&conn, &file_str, "initial", max_per_file);
                                }
                            }
                        }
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
                    if let Err(err) = capture(&conn, &path_str, event_kind, max_per_file) {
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

/// Skip our own backups, editor swap/temp files, the database, `.git` internals
/// and every path matching the configured ignore globs.
fn is_ignored(path: &str, globs: Option<&globset::GlobSet>, db_canon: Option<&Path>) -> bool {
    if snap::is_ignored_name(path) {
        return true;
    }
    // Directories are also tested with a trailing slash so patterns like
    // `**/node_modules/**` match the directory itself, not only its contents.
    if snap::matches_globs(globs, path) || snap::matches_globs(globs, &format!("{path}/")) {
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

/// Attach a non-recursive inotify watch to `dir` and every non-ignored
/// subdirectory. Ignored subtrees are never visited at all.
fn add_dir_watches(
    watcher: &mut notify::RecommendedWatcher,
    dir: &Path,
    globs: Option<&globset::GlobSet>,
    db_canon: Option<&Path>,
) -> Result<()> {
    let dir_str = dir.to_string_lossy().into_owned();
    if is_ignored(&dir_str, globs, db_canon) {
        return Ok(());
    }
    watcher
        .watch(dir, RecursiveMode::NonRecursive)
        .with_context(|| format!("watch {}", dir.display()))?;
    for entry in std::fs::read_dir(dir).with_context(|| format!("read dir {}", dir.display()))? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            add_dir_watches(watcher, &entry.path(), globs, db_canon)?;
        }
    }
    Ok(())
}

/// Collect regular files under `dir`, skipping ignored subtrees entirely.
fn walk_files(dir: &Path, globs: Option<&globset::GlobSet>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk_files_inner(dir, globs, &mut out);
    out
}

fn walk_files_inner(dir: &Path, globs: Option<&globset::GlobSet>, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let Ok(entry) = entry else {
            continue;
        };
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        let path_str = path.to_string_lossy().into_owned();
        if file_type.is_dir() {
            if is_ignored(&path_str, globs, None) {
                continue;
            }
            walk_files_inner(&path, globs, out);
        } else if file_type.is_file() {
            out.push(path);
        }
    }
}

/// Read a file, compress it and insert a snapshot unless it matches the last
/// one, then rotate so only the newest `max_per_file` snapshots remain.
fn capture(
    conn: &rusqlite::Connection,
    path_str: &str,
    event_kind: &str,
    max_per_file: i64,
) -> Result<bool> {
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
    let rotated = db::prune_keep_for_path(conn, path_str, max_per_file)?;
    if rotated > 0 {
        eprintln!("rotated {rotated} old snapshot(s) for {path_str}");
    }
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
