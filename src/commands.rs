use crate::config::Config;
use crate::db;
use crate::snap;
use anyhow::{bail, Context, Result};
use chrono::{Local, TimeZone};
use std::fs;
use std::path::{Path, PathBuf};

fn now_ts() -> i64 {
    Local::now().timestamp()
}

fn fmt_ts(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|| ts.to_string())
}

fn human_size(bytes: i64) -> String {
    let mut size = bytes as f64;
    let units = ["B", "KiB", "MiB", "GiB"];
    let mut idx = 0;
    while size >= 1024.0 && idx < units.len() - 1 {
        size /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", units[idx])
    }
}

/// Load the decompressed contents of a snapshot, fetching the blob by id when the
/// metadata query did not include it.
fn load_content(conn: &rusqlite::Connection, snapshot: &db::Snapshot) -> Result<Vec<u8>> {
    if let Some(content) = &snapshot.content {
        return snap::decompress(content);
    }
    let full = db::get_snapshot(conn, snapshot.id)?
        .with_context(|| format!("snapshot #{} not found", snapshot.id))?;
    snap::decompress(full.content.as_deref().unwrap_or(&[]))
}

/// Recursively collect regular files under a directory (does not follow symlinks).
fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("read dir {}", dir.display()))? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let path = entry.path();
        if file_type.is_dir() {
            collect_files(&path, out)?;
        } else if file_type.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

/// Normalize a user-supplied filter into an absolute path string.
fn filter_prefix(filter: &str) -> String {
    crate::config::normalize_path(filter)
}

fn matches_filter(path_str: &str, filter: &Option<String>) -> bool {
    match filter {
        None => true,
        Some(f) => {
            let prefix = filter_prefix(f);
            path_str == prefix || path_str.starts_with(&format!("{prefix}/"))
        }
    }
}

pub fn init(paths: Vec<String>) -> Result<()> {
    let cfg_path = Config::default_path();
    let mut cfg = if cfg_path.exists() {
        Config::load(&cfg_path)?
    } else {
        Config::default()
    };

    let db_path = cfg.resolved_db_path();
    let conn = db::open(&db_path)?;
    let ts = now_ts();

    let mut added = 0;
    for raw in &paths {
        let resolved = crate::config::normalize_path(raw);
        let pb = PathBuf::from(&resolved);
        if !pb.exists() {
            eprintln!("warning: path does not exist yet: {resolved}");
        }
        if !cfg.watches.contains(&resolved) {
            cfg.watches.push(resolved.clone());
            added += 1;
        }
        db::add_watch(&conn, &resolved, ts)?;
    }

    cfg.save(&cfg_path)?;
    println!("config:  {}", cfg_path.display());
    println!("database: {}", db_path.display());
    if added > 0 {
        println!("added {added} path(s) to watch");
    }
    println!("watched paths: {}", cfg.watches.len());
    Ok(())
}

pub fn status(filter: Option<String>) -> Result<()> {
    let cfg = Config::load_or_default()?;
    let conn = db::open(&cfg.resolved_db_path())?;
    let watches = if cfg.watches.is_empty() {
        db::list_watches(&conn)?
    } else {
        cfg.watches.clone()
    };

    if watches.is_empty() {
        println!("no watched paths (run `dotwatch init <path>`)");
        return Ok(());
    }

    let mut printed = 0;
    for watch in &watches {
        if !matches_filter(watch, &filter) {
            continue;
        }
        let pb = PathBuf::from(watch);
        if pb.is_dir() {
            printed += report_dir(&conn, &pb)?;
        } else {
            println!("{}", report_file(&conn, watch)?);
            printed += 1;
        }
    }
    if printed == 0 {
        println!("no watched paths matched the filter");
    }
    if filter.is_none() {
        print_storage_stats(&conn, &cfg)?;
    }
    Ok(())
}

/// Print where the snapshots live and how big the store is.
fn print_storage_stats(conn: &rusqlite::Connection, cfg: &Config) -> Result<()> {
    let db_path = cfg.resolved_db_path();
    let total = db::count_snapshots(conn, None)?;
    let size_bytes = match std::fs::metadata(&db_path) {
        Ok(meta) => meta.len() as i64,
        Err(_) => 0,
    };
    let size_kib = size_bytes / 1024;
    println!();
    println!(
        "storage: {} ({})",
        db_path.display(),
        if size_kib < 1024 {
            format!("{size_kib} KiB")
        } else {
            format!("{:.1} MiB", size_kib as f64 / 1024.0)
        }
    );
    println!("snapshots stored: {total}");
    Ok(())
}

fn report_file(conn: &rusqlite::Connection, path_str: &str) -> Result<String> {
    let last = db::last_snapshot(conn, path_str)?;
    let pb = PathBuf::from(path_str);
    let state = match fs::read(&pb) {
        Ok(current) => {
            let current_sha = snap::sha256_hex(&current);
            match last {
                None => format!("[new]   {path_str}"),
                Some(s) if s.sha256 == current_sha => {
                    format!("[ok]    {path_str} (snapshot #{})", s.id)
                }
                Some(s) => format!("[dirty] {path_str} (differs from snapshot #{})", s.id),
            }
        }
        Err(_) => match last {
            None => format!("[gone]  {path_str}"),
            Some(s) if s.event_kind == "deleted" => {
                format!("[gone]  {path_str} (deleted, last #{})", s.id)
            }
            Some(s) => format!("[gone]  {path_str} (missing, last #{})", s.id),
        },
    };
    Ok(state)
}

fn report_dir(conn: &rusqlite::Connection, dir: &Path) -> Result<usize> {
    let mut files = Vec::new();
    collect_files(dir, &mut files)?;
    files.sort();
    let mut count = 0;
    for file in files {
        let path_str = file.to_string_lossy().into_owned();
        if snap::is_ignored_name(&path_str) {
            continue;
        }
        println!("{}", report_file(conn, &path_str)?);
        count += 1;
    }
    if count == 0 {
        println!("[empty] {}/", dir.display());
    }
    Ok(count)
}

pub fn list(filter: Option<String>, limit: i64) -> Result<()> {
    let cfg = Config::load_or_default()?;
    let conn = db::open(&cfg.resolved_db_path())?;
    let path_filter = filter.as_deref().map(filter_prefix);
    let rows = db::list_snapshots(&conn, path_filter.as_deref(), limit)?;

    if rows.is_empty() {
        println!("no snapshots");
        return Ok(());
    }

    println!("{:>5}  {:<19}  {:>8}  {:<7}  {:<10}  {}", "ID", "TIME", "SIZE", "EVENT", "SHA", "PATH");
    for s in rows {
        println!(
            "{:>5}  {:<19}  {:>8}  {:<7}  {:<10}  {}",
            s.id,
            fmt_ts(s.created_at),
            human_size(s.size),
            s.event_kind,
            &s.sha256[..10.min(s.sha256.len())],
            s.path
        );
    }
    Ok(())
}

pub fn diff(path: Option<String>, a: Option<i64>, b: Option<i64>) -> Result<()> {
    let cfg = Config::load_or_default()?;
    let conn = db::open(&cfg.resolved_db_path())?;

    match (a, b) {
        (Some(a), Some(b)) => {
            let sa = db::get_snapshot(&conn, a)?
                .with_context(|| format!("snapshot #{a} not found"))?;
            let sb = db::get_snapshot(&conn, b)?
                .with_context(|| format!("snapshot #{b} not found"))?;
            let old = snap::decompress(sa.content.as_deref().unwrap_or(&[]))?;
            let new = snap::decompress(sb.content.as_deref().unwrap_or(&[]))?;
            print_diff(
                &format!("snapshot #{a}"),
                &format!("snapshot #{b}"),
                &String::from_utf8_lossy(&old),
                &String::from_utf8_lossy(&new),
            );
            Ok(())
        }
        (Some(_), None) | (None, Some(_)) => {
            bail!("--a and --b must be used together");
        }
        (None, None) => {
            let path = match path {
                Some(p) => crate::config::normalize_path(&p),
                None => bail!("specify a path, or use --a/--b with two snapshot ids"),
            };
            let last = db::last_snapshot(&conn, &path)?
                .with_context(|| format!("no snapshots for {path}"))?;
            let old = load_content(&conn, &last)?;
            let new_bytes = fs::read(&path).unwrap_or_default();
            print_diff(
                &format!("snapshot #{}", last.id),
                "current",
                &String::from_utf8_lossy(&old),
                &String::from_utf8_lossy(&new_bytes),
            );
            Ok(())
        }
    }
}

fn print_diff(old_label: &str, new_label: &str, old: &str, new: &str) {
    let diff = similar::TextDiff::from_lines(old, new);
    let has_changes = diff.iter_all_changes().any(|c| c.tag() != similar::ChangeTag::Equal);
    if !has_changes {
        println!("no differences between {old_label} and {new_label}");
        return;
    }
    let unified = diff
        .unified_diff()
        .context_radius(3)
        .header(old_label, new_label)
        .to_string();
    print!("{unified}");
}

fn write_file_with_backup(target: &Path, contents: &[u8]) -> Result<()> {
    if target.exists() {
        let mut backup = target.as_os_str().to_owned();
        backup.push(".bak");
        let backup_path = PathBuf::from(backup);
        fs::copy(target, &backup_path)
            .with_context(|| format!("create backup {}", backup_path.display()))?;
    }
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(target, contents).with_context(|| format!("write {}", target.display()))?;
    Ok(())
}

pub fn restore(id: i64) -> Result<()> {
    let cfg = Config::load_or_default()?;
    let conn = db::open(&cfg.resolved_db_path())?;
    let snap = db::get_snapshot(&conn, id)?
        .with_context(|| format!("snapshot #{id} not found"))?;

    if snap.event_kind == "deleted" {
        bail!(
            "snapshot #{id} marks {} as deleted; pick an earlier content snapshot",
            snap.path
        );
    }

    let contents = snap::decompress(snap.content.as_deref().unwrap_or(&[]))?;
    let target = PathBuf::from(&snap.path);
    write_file_with_backup(&target, &contents)?;
    println!("restored {} to snapshot #{} ({})", snap.path, snap.id, human_size(snap.size));
    Ok(())
}

pub fn undo(minutes: i64) -> Result<()> {
    if minutes <= 0 {
        bail!("--minutes must be positive");
    }
    let cfg = Config::load_or_default()?;
    let conn = db::open(&cfg.resolved_db_path())?;

    let now = now_ts();
    let since = now - minutes * 60;
    let changed = db::paths_changed_since(&conn, since)?;
    if changed.is_empty() {
        println!("nothing changed in the last {minutes} minute(s)");
        return Ok(());
    }

    let mut reverted = 0;
    for path_str in changed {
        if let Some(before) = db::last_snapshot_before(&conn, &path_str, since)? {
            let target = PathBuf::from(&path_str);
            if before.event_kind == "deleted" {
                // The file was already gone before the window; re-remove it.
                if target.exists() {
                    fs::remove_file(&target)
                        .with_context(|| format!("remove {}", target.display()))?;
                    println!("removed {} (was absent before undo window)", path_str);
                    reverted += 1;
                }
                continue;
            }
            let contents = load_content(&conn, &before)?;
            write_file_with_backup(&target, &contents)?;
            println!("restored {} to snapshot #{}", path_str, before.id);
            reverted += 1;
        } else if let Some(first) = db::first_snapshot_at_or_after(&conn, &path_str, since)? {
            // No state existed before the window: the file was created inside it.
            if first.event_kind != "deleted" {
                let target = PathBuf::from(&path_str);
                if target.exists() {
                    let mut backup = target.as_os_str().to_owned();
                    backup.push(".bak");
                    let backup_path = PathBuf::from(backup);
                    fs::copy(&target, &backup_path).ok();
                    fs::remove_file(&target)
                        .with_context(|| format!("remove {}", target.display()))?;
                }
                println!("removed {} (created within undo window)", path_str);
                reverted += 1;
            }
        }
    }

    if reverted == 0 {
        println!("nothing to undo in the last {minutes} minute(s)");
    } else {
        println!("undo complete: {reverted} path(s) reverted");
    }
    Ok(())
}

pub fn prune(keep: usize, older_than_days: Option<i64>, vacuum: bool, dry_run: bool) -> Result<()> {
    let cfg = Config::load_or_default()?;
    let db_path = cfg.resolved_db_path();
    let conn = db::open(&db_path)?;

    let mut total_removed = 0;

    if keep > 0 {
        let watches = db::list_watches(&conn)?;
        for path in watches {
            let removed = if dry_run {
                let mut stmt = conn.prepare(
                    "SELECT COUNT(*) FROM snapshots WHERE path = ?1 AND id NOT IN (
                         SELECT id FROM snapshots WHERE path = ?1
                         ORDER BY created_at DESC, id DESC LIMIT ?2
                     )",
                )?;
                let count: i64 = stmt.query_row(rusqlite::params![path, keep as i64], |row| row.get(0))?;
                count as usize
            } else {
                db::prune_keep_for_path(&conn, &path, keep as i64)?
            };
            if removed > 0 {
                if dry_run {
                    println!("[dry-run] would prune {removed} old snapshot(s) for {path} (keeping newest {keep})");
                } else {
                    println!("pruned {removed} old snapshot(s) for {path} (keeping newest {keep})");
                }
                total_removed += removed;
            }
        }
    }

    if let Some(days) = older_than_days {
        if days <= 0 {
            anyhow::bail!("--older-than-days must be positive");
        }
        let cutoff = now_ts() - days * 86400;
        let removed = if dry_run {
            let mut stmt = conn.prepare("SELECT COUNT(*) FROM snapshots WHERE created_at < ?1")?;
            let count: i64 = stmt.query_row(rusqlite::params![cutoff], |row| row.get(0))?;
            count as usize
        } else {
            db::prune_older_than(&conn, cutoff)?
        };
        if dry_run {
            println!("[dry-run] would prune {removed} snapshot(s) older than {days} day(s)");
        } else {
            println!("pruned {removed} snapshot(s) older than {days} day(s)");
        }
        total_removed += removed;
    }

    if vacuum {
        if dry_run {
            println!("[dry-run] would vacuum database");
        } else {
            println!("vacuuming database...");
            conn.execute("VACUUM", [])?;
            println!("database vacuumed");
        }
    }

    let remaining = db::count_snapshots(&conn, None)?;
    if dry_run {
        println!("[dry-run] prune simulation complete: would remove {total_removed} snapshot(s), {remaining} remain in database");
    } else if total_removed == 0 && !vacuum {
        println!("nothing to prune ({remaining} snapshot(s) in database)");
    } else {
        println!(
            "prune complete: removed {total_removed} snapshot(s), {remaining} remain in database"
        );
    }
    Ok(())
}
