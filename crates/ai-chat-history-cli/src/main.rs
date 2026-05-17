use std::path::PathBuf;

use ai_chat_history_core::{
    default_database_path, preview_official_export_file, scan_browser_history, ConnectionOptions,
    ConversationStore, ScanOptions,
};
use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "ai-chat-history")]
#[command(about = "Search AI chat conversations from local browser history")]
struct Cli {
    #[arg(long, global = true)]
    database: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Scan {
        #[arg(long)]
        limit: Option<usize>,
    },
    PreviewOfficialExport {
        path: PathBuf,
    },
    Search {
        query: String,

        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let database_path = cli.database.unwrap_or_else(default_database_path);

    match cli.command {
        Command::Scan { limit } => {
            let records = scan_browser_history(&ScanOptions { limit })?;
            let mut store = ConversationStore::open(&ConnectionOptions {
                path: database_path.clone(),
            })?;
            let stored = store.upsert_many(&records)?;

            println!("scanned {} conversations", records.len());
            println!("stored {} conversations", stored);
            println!("database {}", database_path.display());
        }
        Command::PreviewOfficialExport { path } => {
            let summary = preview_official_export_file(&path)?;

            println!("files processed {}", summary.files_processed);
            println!("conversations {}", summary.conversations_imported);
            println!("messages {}", summary.messages_imported);
        }
        Command::Search { query, limit } => {
            let store = ConversationStore::open(&ConnectionOptions {
                path: database_path,
            })?;
            let results = store.search(&query, limit)?;

            for result in results {
                println!(
                    "[{}] {}",
                    result.service.display_name(),
                    fallback_title(&result.title)
                );
                println!(
                    "{} / {} {} / {}",
                    result.last_seen_at.format("%Y-%m-%d %H:%M"),
                    result.browser,
                    result.profile,
                    if result.has_body {
                        "本文あり"
                    } else {
                        "タイトルのみ"
                    }
                );
                println!("{}", result.url);
                println!();
            }
        }
    }

    Ok(())
}

fn fallback_title(title: &str) -> &str {
    if title.trim().is_empty() {
        "(no title)"
    } else {
        title
    }
}
