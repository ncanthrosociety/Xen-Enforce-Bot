//! `xeb`: the verification bot and its web pages, in one program.

use std::process::ExitCode;

use clap::{Parser, Subcommand};
use xeb::config::Settings;
use xeb::store::{KeyInit, Store};

#[derive(Parser)]
#[command(name = "xeb", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the bot and the web pages.
    Serve,
    /// Apply database schema migrations, then exit.
    Migrate,
    /// Check settings, database and keys, then exit.
    Check,
}

impl Command {
    fn name(&self) -> &'static str {
        match self {
            Command::Serve => "serve",
            Command::Migrate => "migrate",
            Command::Check => "check",
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let outcome = match cli.command {
        Command::Migrate => migrate().await,
        // The rest are filled in by later tasks.
        other => Err(format!("{} is not implemented yet", other.name())),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xeb: {message}");
            ExitCode::from(2)
        }
    }
}

async fn migrate() -> Result<(), String> {
    let settings = Settings::from_env().map_err(|e| e.to_string())?;
    let store = Store::connect(&settings).await.map_err(|e| e.to_string())?;
    let count = store.migrate().await.map_err(|e| e.to_string())?;
    let keys = match store.initialise_keys().await.map_err(|e| e.to_string())? {
        KeyInit::Written => "key check written",
        KeyInit::AlreadyCorrect => "key check matches",
    };
    println!("schema is up to date ({count} migrations); {keys}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn command_line_is_well_formed() {
        Cli::command().debug_assert();
    }

    #[test]
    fn all_three_commands_are_listed() {
        let names: Vec<String> = Cli::command()
            .get_subcommands()
            .map(|c| c.get_name().to_string())
            .collect();
        assert_eq!(names, ["serve", "migrate", "check"]);
    }
}
