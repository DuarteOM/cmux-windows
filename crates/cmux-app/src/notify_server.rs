//! Localhost TCP listener for `cmux-windows notify`.
//!
//! The app listens on `127.0.0.1:<notify_port>` (default 45931). The `notify`
//! subcommand connects, sends one JSON line
//! `{"title": "...", "body": "..."}` and disconnects. Each message is
//! forwarded to the UI thread through a channel.
//!
//! A plain TCP socket is used instead of a named pipe on purpose: it works
//! the same on Windows and on other platforms, and it is trivially testable.

use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::sync::mpsc::Sender;
use std::thread;

/// A notification delivered by the `notify` subcommand.
#[derive(Debug, Clone)]
pub struct NotifyMessage {
    pub title: Option<String>,
    pub body: String,
}

/// Spawn the listener thread. Failures (e.g. the port is already taken by
/// another cmux-windows instance) are logged and ignored: the app works
/// fine without the listener.
pub fn spawn(port: u16, tx: Sender<NotifyMessage>) {
    thread::spawn(move || {
        let listener = match TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("cmux-windows: notify listener on 127.0.0.1:{port} failed: {e}");
                return;
            }
        };
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                continue;
            };
            let tx = tx.clone();
            thread::spawn(move || {
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    return;
                }
                let value: serde_json::Value = match serde_json::from_str(&line) {
                    Ok(v) => v,
                    Err(_) => return,
                };
                let body = match value.get("body").and_then(|b| b.as_str()) {
                    Some(b) if !b.is_empty() => b.to_string(),
                    _ => return,
                };
                let title = value
                    .get("title")
                    .and_then(|t| t.as_str())
                    .map(|t| t.to_string());
                let _ = tx.send(NotifyMessage { title, body });
            });
        }
    });
}
