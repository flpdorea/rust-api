use std::{error::Error, net::Ipv4Addr, path::PathBuf, sync::Arc};

use clap::{Parser, Subcommand, ValueEnum};
use ledger_core::{Actor, OperatorId, UserId};
use ledger_store::Store;
use tokio::net::TcpListener;

#[derive(Parser)]
#[command(about = "A double-entry ledger over HTTP")]
struct Cli {
    /// The SQLite file with the ledger, created when missing
    #[arg(long, env = "LEDGER_DATABASE", default_value = "ledger.db")]
    database: PathBuf,
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Serve the API on localhost
    Serve {
        #[arg(long, env = "PORT", default_value_t = 4600)]
        port: u16,
    },
    /// Create an API token and print it. It cannot be shown again.
    CreateToken { kind: ActorKind, id: u32 },
}

#[derive(Clone, Copy, ValueEnum)]
enum ActorKind {
    User,
    Operator,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    let cli = Cli::parse();
    let store = Store::open(&cli.database)
        .map_err(|error| format!("cannot open {}: {error}", cli.database.display()))?;
    match cli.action {
        Action::Serve { port } => serve(store, port).await,
        Action::CreateToken { kind, id } => {
            let actor = match kind {
                ActorKind::User => Actor::User(UserId(id)),
                ActorKind::Operator => Actor::Operator(OperatorId(id)),
            };
            println!("{}", ledger_api::create_token(&store, actor)?);
            Ok(())
        }
    }
}

async fn serve(store: Store, port: u16) -> Result<(), Box<dyn Error>> {
    // There is no TLS, so the server must not be reachable from other machines.
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .map_err(|error| format!("cannot listen on port {port}: {error}"))?;
    tracing::info!("listening on http://{}", listener.local_addr()?);
    axum::serve(listener, ledger_api::build_app(Arc::new(store))).await?;
    Ok(())
}
