use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub id: i64,
    pub path: String,
    pub sha256: String,
    pub size: i64,
    pub event_kind: String,
    pub created_at: i64,
    /// Compressed (zstd) file contents, only loaded on demand.
    pub content: Option<Vec<u8>>,
}

pub fn open(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create {}", parent.display()))?;
        }
    }
    let conn = Connection::open(path).with_context(|| format!("open db {}", path.display()))?;
    let _ = conn.pragma_update(None, "journal_mode", "WAL");
    init_schema(&conn)?;
    Ok(conn)
}

pub fn init_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS watches (
             id INTEGER PRIMARY KEY,
             path TEXT NOT NULL UNIQUE,
             created_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS snapshots (
             id INTEGER PRIMARY KEY,
             path TEXT NOT NULL,
             sha256 TEXT NOT NULL,
             size INTEGER NOT NULL,
             event_kind TEXT NOT NULL,
             content BLOB NOT NULL,
             created_at INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_snap_path_time ON snapshots(path, created_at);",
    )?;
    Ok(())
}

pub fn add_watch(conn: &Connection, path: &str, created_at: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO watches(path, created_at) VALUES (?1, ?2) ON CONFLICT(path) DO NOTHING",
        params![path, created_at],
    )?;
    Ok(())
}

pub fn list_watches(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT path FROM watches ORDER BY path")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub fn insert_snapshot(
    conn: &Connection,
    path: &str,
    sha256: &str,
    size: i64,
    event_kind: &str,
    content: &[u8],
    created_at: i64,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO snapshots(path, sha256, size, event_kind, content, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![path, sha256, size, event_kind, content, created_at],
    )?;
    Ok(conn.last_insert_rowid())
}

fn row_without_content(row: &rusqlite::Row) -> rusqlite::Result<Snapshot> {
    Ok(Snapshot {
        id: row.get(0)?,
        path: row.get(1)?,
        sha256: row.get(2)?,
        size: row.get(3)?,
        event_kind: row.get(4)?,
        created_at: row.get(5)?,
        content: None,
    })
}

pub fn last_snapshot(conn: &Connection, path: &str) -> Result<Option<Snapshot>> {
    conn.query_row(
        "SELECT id, path, sha256, size, event_kind, created_at
         FROM snapshots WHERE path = ?1
         ORDER BY created_at DESC, id DESC LIMIT 1",
        params![path],
        row_without_content,
    )
    .optional()
    .map_err(Into::into)
}

pub fn get_snapshot(conn: &Connection, id: i64) -> Result<Option<Snapshot>> {
    conn.query_row(
        "SELECT id, path, sha256, size, event_kind, created_at, content
         FROM snapshots WHERE id = ?1",
        params![id],
        |row| {
            Ok(Snapshot {
                id: row.get(0)?,
                path: row.get(1)?,
                sha256: row.get(2)?,
                size: row.get(3)?,
                event_kind: row.get(4)?,
                created_at: row.get(5)?,
                content: Some(row.get(6)?),
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

pub fn list_snapshots(
    conn: &Connection,
    path: Option<&str>,
    limit: i64,
) -> Result<Vec<Snapshot>> {
    let mut out = Vec::new();
    if let Some(path) = path {
        let mut stmt = conn.prepare(
            "SELECT id, path, sha256, size, event_kind, created_at
             FROM snapshots WHERE path = ?1
             ORDER BY created_at DESC, id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![path, limit], row_without_content)?;
        for row in rows {
            out.push(row?);
        }
    } else {
        let mut stmt = conn.prepare(
            "SELECT id, path, sha256, size, event_kind, created_at
             FROM snapshots ORDER BY created_at DESC, id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit], row_without_content)?;
        for row in rows {
            out.push(row?);
        }
    }
    Ok(out)
}

pub fn paths_changed_since(conn: &Connection, since: i64) -> Result<Vec<String>> {
    let mut stmt =
        conn.prepare("SELECT DISTINCT path FROM snapshots WHERE created_at >= ?1 ORDER BY path")?;
    let rows = stmt.query_map(params![since], |row| row.get::<_, String>(0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub fn last_snapshot_before(
    conn: &Connection,
    path: &str,
    before: i64,
) -> Result<Option<Snapshot>> {
    conn.query_row(
        "SELECT id, path, sha256, size, event_kind, created_at
         FROM snapshots WHERE path = ?1 AND created_at < ?2
         ORDER BY created_at DESC, id DESC LIMIT 1",
        params![path, before],
        row_without_content,
    )
    .optional()
    .map_err(Into::into)
}

pub fn first_snapshot_at_or_after(
    conn: &Connection,
    path: &str,
    since: i64,
) -> Result<Option<Snapshot>> {
    conn.query_row(
        "SELECT id, path, sha256, size, event_kind, created_at
         FROM snapshots WHERE path = ?1 AND created_at >= ?2
         ORDER BY created_at ASC, id ASC LIMIT 1",
        params![path, since],
        row_without_content,
    )
    .optional()
    .map_err(Into::into)
}

/// Keep only the newest `keep` snapshots for one path. Returns deleted rows.
pub fn prune_keep_for_path(conn: &Connection, path: &str, keep: i64) -> Result<usize> {
    let changed = conn.execute(
        "DELETE FROM snapshots WHERE path = ?1 AND id NOT IN (
             SELECT id FROM snapshots WHERE path = ?1
             ORDER BY created_at DESC, id DESC LIMIT ?2
         )",
        params![path, keep],
    )?;
    Ok(changed)
}

pub fn prune_older_than(conn: &Connection, cutoff: i64) -> Result<usize> {
    let changed = conn.execute(
        "DELETE FROM snapshots WHERE created_at < ?1",
        params![cutoff],
    )?;
    Ok(changed)
}

/// Count snapshots in the database, optionally filtered by path.
pub fn count_snapshots(conn: &Connection, path: Option<&str>) -> Result<i64> {
    let count: i64 = match path {
        Some(p) => conn.query_row(
            "SELECT COUNT(*) FROM snapshots WHERE path = ?1",
            params![p],
            |row| row.get(0),
        )?,
        None => conn.query_row("SELECT COUNT(*) FROM snapshots", [], |row| row.get(0))?,
    };
    Ok(count)
}
