//! Runs the real program, the way its owner does.

#![allow(clippy::unwrap_used)] // Clippy sees the helpers here as normal code.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

use tempfile::TempDir;

fn program(database: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ledger-api"));
    command
        .env("LEDGER_DATABASE", database)
        .env("NO_COLOR", "1")
        .env_remove("RUST_LOG");
    command
}

/// Stops the server when the test ends, also when it fails.
struct Server {
    process: Child,
    address: SocketAddr,
}

impl Server {
    fn start(database: &Path) -> Self {
        let mut process = program(database)
            .args(["serve", "--port", "0"])
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        let log = process.stderr.as_mut().unwrap();
        BufReader::new(log).read_line(&mut line).unwrap();
        let address = line.trim().split_once("http://").unwrap().1;
        Self {
            address: address.parse().unwrap(),
            process,
        }
    }

    fn get(&self, token: &str, path: &str) -> String {
        let mut stream = TcpStream::connect(self.address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\
             Authorization: Bearer {token}\r\n\r\n",
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[test]
fn a_created_token_works_on_a_server_that_only_this_machine_reaches() {
    let folder = TempDir::new().unwrap();
    let database = folder.path().join("ledger.db");
    let server = Server::start(&database);
    assert!(server.address.ip().is_loopback());

    // Works while the server runs, because both open the same file.
    let created = program(&database)
        .args(["create-token", "user", "7"])
        .output()
        .unwrap();
    assert!(created.status.success());
    let token = String::from_utf8(created.stdout).unwrap();
    let known = server.get(token.trim(), "/accounts/0");
    assert!(known.contains("accountNotFound"), "{known}");
    let unknown = server.get("wrong", "/accounts/0");
    assert!(unknown.contains("unauthorized"), "{unknown}");
}

#[test]
fn a_file_that_cannot_be_opened_is_reported() {
    let folder = TempDir::new().unwrap();
    let output = program(&folder.path().join("missing/ledger.db"))
        .args(["create-token", "user", "7"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("cannot open"), "{error}");
}
