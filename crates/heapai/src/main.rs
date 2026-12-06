//! `heapai` — Heap-Analyzer AI command line.
//!
//! * `heapai analyze <dump>` prints a summary, the crash site, the findings and the top classes.
//! * `heapai mcp --allow-dir <dir>` serves read-only MCP tools over stdio.
//! * `heapai bench ...` (built with `--features bench`) grades an AI provider on dumps with known answers.

#[cfg(feature = "bench")]
mod bench;
mod gate;
mod mcp;
mod report;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "heapai",
    version,
    about = "Heap-Analyzer AI — Java heap dump analysis"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Analyse a heap dump and print the result.
    Analyze {
        /// Path to the .hprof file.
        dump: PathBuf,
        /// Print JSON instead of text.
        #[arg(long)]
        json: bool,
        /// Number of histogram rows to show.
        #[arg(long, default_value_t = 20)]
        top: usize,
    },
    /// Serve read-only MCP tools over stdio for AI agents (Claude Code, Codex, Cursor, …).
    Mcp {
        /// Folder the agent may open dumps from (repeatable). Nothing is allowed by default.
        #[arg(long = "allow-dir")]
        allow_dirs: Vec<PathBuf>,
    },
    /// Grade an AI provider on dumps whose answers are known. Each `<name>.hprof` needs a
    /// `<name>.expected.json`; an optional `"ai": {"real": ["ClassName", ...]}` block lists the classes an
    /// AI should call real. API keys come from the HEAPAI_BENCH_KEY environment variable.
    #[cfg(feature = "bench")]
    Bench {
        /// anthropic, openai (any OpenAI-compatible URL), claude_code or codex.
        #[arg(long)]
        kind: String,
        /// Base URL for openai-compatible providers (Gemini, Ollama, ...).
        #[arg(long)]
        url: Option<String>,
        #[arg(long)]
        model: String,
        /// full, redacted or summaries.
        #[arg(long, default_value = "full")]
        level: String,
        #[arg(long)]
        dumps: PathBuf,
        #[arg(long, default_value = "testing/results")]
        out: PathBuf,
        /// Required: the bench sends evidence from the dumps to the provider.
        #[arg(long)]
        allow_network: bool,
    },
}

fn main() -> anyhow::Result<()> {
    match Cli::parse().cmd {
        Cmd::Analyze { dump, json, top } => report::analyze(&dump, json, top),
        Cmd::Mcp { allow_dirs } => {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()?;
            rt.block_on(mcp::serve(allow_dirs))
        }
        #[cfg(feature = "bench")]
        Cmd::Bench {
            kind,
            url,
            model,
            level,
            dumps,
            out,
            allow_network,
        } => {
            let p = bench::run(&bench::BenchArgs {
                kind,
                url,
                model,
                level,
                dumps,
                out,
                allow_network,
            })?;
            println!("{}", p.display());
            Ok(())
        }
    }
}
