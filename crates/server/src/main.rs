use clap::{Parser, Subcommand};
use supermorph::{AppState, Config, app, auth, config::admin_bootstrap_from_env};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "supermorph", version, about = "Self-hosted Morphe patching server")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the server (default).
    Serve,
    /// Set a new admin password (and optionally username); ends all sessions.
    ResetAdmin {
        /// New username. Omit to keep the current one.
        #[arg(long)]
        username: Option<String>,
        /// New password. Prefer the SUPERMORPH_NEW_PASSWORD env var so it
        /// stays out of shell history and the process list.
        #[arg(long, env = "SUPERMORPH_NEW_PASSWORD", hide_env_values = true)]
        password: String,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "supermorph=info,tower_http=info".into()))
        .init();

    let cli = Cli::parse();
    let config = Config::from_env()?;
    let state = AppState::init(config).await?;

    match cli.command.unwrap_or(Command::Serve) {
        Command::ResetAdmin { username, password } => {
            auth::reset_admin(&state.db, username.as_deref(), &password).await?;
            println!("Admin reset. All sessions were ended.");
        }
        Command::Serve => {
            if let Some((username, password)) = admin_bootstrap_from_env()?
                && auth::bootstrap_admin(&state.db, username.as_deref(), &password).await?
            {
                tracing::info!("created admin account from environment");
            }
            state.start_worker();
            state.start_automation();
            let listener = tokio::net::TcpListener::bind(state.config.bind).await?;
            tracing::info!("listening on http://{}", listener.local_addr()?);
            axum::serve(listener, app::router(state))
                .with_graceful_shutdown(shutdown())
                .await?;
        }
    }
    Ok(())
}

async fn shutdown() {
    let _ = tokio::signal::ctrl_c().await;
}
