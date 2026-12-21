mod commands;
mod config;
mod daemon;
mod db;
mod snap;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "dotwatch", version, about = "Local time machine for your config files")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Initialize the config and database, optionally adding paths to watch
    Init {
        /// Files or directories to watch (added to the config)
        paths: Vec<String>,
    },
    /// Run the background watcher daemon (in the foreground)
    Daemon {
        /// Keep running in the foreground (this is the normal mode for a service)
        #[arg(long)]
        foreground: bool,
    },
    /// Show the sync status of watched paths
    Status {
        /// Restrict output to one path (or files under a watched directory)
        path: Option<String>,
    },
    /// Show a unified diff
    Diff {
        /// Diff the last snapshot of this path against the current file
        path: Option<String>,
        /// First snapshot id (use together with --b)
        #[arg(long)]
        a: Option<i64>,
        /// Second snapshot id (use together with --a)
        #[arg(long)]
        b: Option<i64>,
    },
    /// List the snapshot history
    List {
        /// Restrict to one path
        path: Option<String>,
        /// Maximum number of entries to show
        #[arg(short = 'n', long, default_value_t = 20)]
        limit: i64,
    },
    /// Restore a file to the state captured in a snapshot id
    Restore {
        /// Snapshot id (see `dotwatch list`)
        id: i64,
    },
    /// Revert every path changed in the last N minutes to the state before that window
    Undo {
        /// Size of the time window, in minutes
        #[arg(default_value_t = 5)]
        minutes: i64,
    },
    /// Prune old snapshots (by count, age, or vacuum the database)
    Prune {
        /// Keep only N newest snapshots per file (0 to skip count pruning)
        #[arg(long, default_value_t = 50)]
        keep: usize,
        /// Prune snapshots older than this number of days
        #[arg(long)]
        older_than_days: Option<i64>,
        /// Vacuum the database to reclaim disk space
        #[arg(long)]
        vacuum: bool,
        /// Simulate pruning without making actual database changes
        #[arg(long)]
        dry_run: bool,
    },
}

fn main() {
    let cli = Cli::parse();
    let code = match run(cli) {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("dotwatch: {err:#}");
            1
        }
    };
    std::process::exit(code);
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Init { paths } => commands::init(paths),
        Command::Daemon { foreground } => daemon::run(foreground),
        Command::Status { path } => commands::status(path),
        Command::Diff { path, a, b } => commands::diff(path, a, b),
        Command::List { path, limit } => commands::list(path, limit),
        Command::Restore { id } => commands::restore(id),
        Command::Undo { minutes } => commands::undo(minutes),
        Command::Prune { keep, older_than_days, vacuum, dry_run } => commands::prune(keep, older_than_days, vacuum, dry_run),
    }
}
