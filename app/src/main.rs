//! `xeb`: the verification bot and its web pages, in one program.

use std::process::ExitCode;

use clap::{Parser, Subcommand};
use xeb::bot::errors::install_panic_hook;
use xeb::bot::{self, BotError, Hooks, Router, Services};
use xeb::config::{BotSettings, Settings, WebSettings};
use xeb::moderation::Phrases;
use xeb::settings::Groups;
use xeb::shutdown::Shutdown;
use xeb::store::{KeyInit, Store};
use xeb::telegram::Client;
use xeb::web::{AppState, serve};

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

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let outcome = match cli.command {
        Command::Migrate => migrate().await,
        Command::Check => check().await,
        Command::Serve => serve_all().await,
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

/// The web pages and the bot together. The pages never wait for Telegram.
async fn serve_all() -> Result<(), String> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    install_panic_hook();
    let settings = Settings::from_env().map_err(|e| e.to_string())?;
    // Everything missing is named at once.
    let (web, bot) = match (WebSettings::from_env(), BotSettings::from_env()) {
        (Ok(web), Ok(bot)) => (web, bot),
        (web, bot) => {
            let problems: Vec<String> = [web.err(), bot.err()]
                .into_iter()
                .flatten()
                .map(|e| e.to_string())
                .collect();
            return Err(problems.join("\n"));
        }
    };
    let phrases = Phrases::load(bot.phrases_file.as_deref()).map_err(|e| e.to_string())?;
    let store = Store::connect(&settings).await.map_err(|e| e.to_string())?;
    store.require_keys().await.map_err(|e| e.to_string())?;
    if bot.api_base.is_some() {
        tracing::info!("using a non-default Telegram server");
    }
    let client = Client::new(bot.api_base.as_deref(), bot.token)
        .map_err(|e| format!("cannot set up the Telegram client: {e}"))?;
    let groups = Groups::new(store.clone());
    let listener = tokio::net::TcpListener::bind(web.listen)
        .await
        .map_err(|e| format!("cannot listen on {}: {e}", web.listen))?;
    tracing::info!(address = %web.listen, "listening");
    let state = AppState::new(store.clone(), web)
        .map_err(|e| format!("cannot set up the web client: {e}"))?;

    let shutdown = Shutdown::default();
    tokio::spawn({
        let shutdown = shutdown.clone();
        async move {
            shutdown_signal().await;
            shutdown.request();
        }
    });
    let mut pages = tokio::spawn({
        let shutdown = shutdown.clone();
        serve(listener, state, async move { shutdown.wait().await })
    });
    let endpoint = bot.endpoint;
    let services = Services {
        client: client.clone(),
        store,
        groups: groups.clone(),
    };
    let mut bot = tokio::spawn(bot::run(
        client,
        groups,
        move |me| Router::new(hooks(&endpoint, phrases), services, me),
        shutdown.clone(),
    ));
    // Whichever ends first, for whatever reason, the other is asked to stop and waited for.
    let (pages, bot) = tokio::select! {
        ended = &mut pages => {
            shutdown.request();
            (ended, bot.await)
        }
        ended = &mut bot => {
            shutdown.request();
            (pages.await, ended)
        }
    };
    match bot {
        Ok(Ok(())) => {}
        Ok(Err(error @ BotError::TokenRejected)) => return Err(error.to_string()),
        Err(_) => return Err("the bot stopped unexpectedly".into()),
    }
    match pages {
        Ok(served) => served.map_err(|e| format!("web server failed: {e}")),
        Err(_) => Err("the web server stopped unexpectedly".into()),
    }
}

/// What the bot does.
fn hooks(endpoint: &str, phrases: Phrases) -> Hooks {
    let mut hooks = Hooks::default();
    #[cfg(feature = "test-hooks")]
    xeb::bot::test_hooks::add(&mut hooks);
    // Its join filters come before the challenge.
    xeb::moderation::add(&mut hooks, phrases);
    xeb::verification::add(&mut hooks, endpoint);
    hooks.job(xeb::cleanup::Sweeper);
    hooks
}

/// Completes on Ctrl-C or SIGTERM (what `docker stop` sends).
async fn shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let Ok(mut terminate) = signal(SignalKind::terminate()) else {
        let _ = tokio::signal::ctrl_c().await;
        return;
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
    tracing::info!("stopping");
}

/// Reports each part on its own line. Later parts are skipped once one fails, since they
/// depend on it. Nothing is written, and no secret is printed.
async fn check() -> Result<(), String> {
    let settings = match Settings::from_env() {
        Ok(settings) => settings,
        Err(e) => {
            println!("settings: FAILED\n{e}");
            return Err("a check failed".into());
        }
    };
    println!("settings: ok");
    let store = match Store::connect(&settings).await {
        Ok(store) => store,
        Err(e) => {
            println!("database: FAILED ({e})");
            return Err("a check failed".into());
        }
    };
    println!("database: ok");
    if let Err(e) = store.require_keys().await {
        println!("keys: FAILED ({e})");
        return Err("a check failed".into());
    }
    println!("keys: ok");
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
