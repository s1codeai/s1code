use std::path::PathBuf;

use clap::Parser;
use s1_fake_agent::{BASIC, ReplayOptions, load, parse, replay};

#[derive(Parser)]
#[command(
    name = "s1-fake-agent",
    about = "Replays a recorded ACP session over stdio"
)]
struct Cli {
    #[arg(long, env = "S1_FAKE_SCENARIO")]
    scenario: Option<PathBuf>,
    #[arg(long, default_value_t = 1.0)]
    speed: f64,
    #[arg(long, default_value_t = 400)]
    max_gap_ms: u64,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    let frames = match &cli.scenario {
        Some(path) => load(path),
        None => parse(BASIC),
    };
    let frames = match frames {
        Ok(frames) => frames,
        Err(err) => {
            eprintln!("s1-fake-agent: {err}");
            return std::process::ExitCode::from(2);
        }
    };
    let options = ReplayOptions {
        speed: cli.speed,
        max_gap_ms: cli.max_gap_ms,
    };
    match replay(&frames, tokio::io::stdin(), tokio::io::stdout(), options).await {
        Ok(stats) => {
            eprintln!(
                "s1-fake-agent: sent {} received {} unexpected {}",
                stats.sent, stats.received, stats.unexpected
            );
            std::process::ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("s1-fake-agent: {err}");
            std::process::ExitCode::FAILURE
        }
    }
}
