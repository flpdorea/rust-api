use std::{env, error::Error, net::Ipv4Addr};

use tokio::net::TcpListener;

const DEFAULT_PORT: u16 = 4600;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let port = match env::var("PORT") {
        Ok(value) => value
            .parse()
            .map_err(|error| format!("invalid PORT {value:?}: {error}"))?,
        Err(env::VarError::NotPresent) => DEFAULT_PORT,
        Err(error) => return Err(error.into()),
    };

    // There is no TLS, so the server must not be reachable from other machines.
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .map_err(|error| format!("cannot listen on port {port}: {error}"))?;
    println!("listening on http://{}", listener.local_addr()?);
    axum::serve(listener, ledger_api::build_app()).await?;
    Ok(())
}
