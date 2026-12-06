//! `xeb`: the verification bot and its web pages, in one program.

use std::process::ExitCode;

use clap::{Parser, Subcommand};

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

fn main() -> ExitCode {
    let cli = Cli::parse();
    // Each command is filled in by a later task.
    eprintln!("xeb {}: not implemented yet", cli.command.name());
    ExitCode::from(2)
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
