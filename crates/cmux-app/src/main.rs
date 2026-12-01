//! cmux-windows: a terminal with vertical tabs and notifications for AI
//! coding agents, for Windows.
//!
//! Usage:
//!   cmux-windows                 Launch the GUI.
//!   cmux-windows notify --title <title> --body <body>
//!                                Send a notification to the running app
//!                                (falls back to a Windows toast when the
//!                                app is not running).
//!   cmux-windows --version       Print the version.
//!   cmux-windows --help          Print this help.

mod app;
mod notify_server;
mod toast;

use app::CmuxApp;
use cmux_core::config::Config;
use std::io::Write;
use std::net::TcpStream;
use std::sync::mpsc;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("notify") => cli_notify(&args[2..]),
        Some("--version") | Some("-V") => {
            println!("cmux-windows {}", env!("CARGO_PKG_VERSION"));
        }
        Some("--help") | Some("-h") | Some("help") => print_help(),
        Some(other) => {
            eprintln!("cmux-windows: unknown argument {other:?}");
            print_help();
            std::process::exit(2);
        }
        None => run_gui(),
    }
}

fn print_help() {
    println!("cmux-windows {}", env!("CARGO_PKG_VERSION"));
    println!("A terminal with vertical tabs and notifications for AI coding agents, for Windows.");
    println!();
    println!("Usage:");
    println!("  cmux-windows                 Launch the GUI.");
    println!("  cmux-windows notify --title <title> --body <body>");
    println!("                               Send a notification to the running app.");
    println!("  cmux-windows --version       Print the version.");
    println!("  cmux-windows --help          Print this help.");
    println!();
    println!("Config file: %APPDATA%\\cmux-windows\\config.toml");
    println!("Keyboard shortcuts: Ctrl+T new tab, Ctrl+D split right,");
    println!("  Ctrl+Shift+D split down, Ctrl+1..9 jump to tab, Ctrl+B sidebar,");
    println!("  Ctrl+I notifications, Ctrl+Shift+U latest unread, Ctrl+K clear.");
    println!("  Ctrl+V (or Shift+Insert, or right-click) pastes the clipboard");
}

/// `cmux-windows notify`: deliver a notification to the running app over
/// localhost, or show a Windows toast directly when the app is not running.
fn cli_notify(args: &[String]) {
    let mut title: Option<String> = None;
    let mut body: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--title" => {
                title = args.get(i + 1).cloned();
                i += 2;
            }
            "--body" => {
                body = args.get(i + 1).cloned();
                i += 2;
            }
            other => {
                eprintln!("cmux-windows notify: unknown argument {other:?}");
                std::process::exit(2);
            }
        }
    }
    let Some(body) = body.filter(|b| !b.is_empty()) else {
        eprintln!("cmux-windows notify: --body is required");
        std::process::exit(2);
    };

    let port = Config::load().notify_port;
    let payload = serde_json::json!({ "title": title, "body": body }).to_string();
    let delivered = TcpStream::connect(("127.0.0.1", port))
        .and_then(|mut stream| {
            stream.write_all(payload.as_bytes())?;
            stream.write_all(b"\n")?;
            stream.flush()
        })
        .is_ok();

    if delivered {
        println!("Notification sent to cmux-windows.");
    } else {
        // No app listening: show the toast directly so the message is
        // still seen.
        toast::show(title.as_deref().unwrap_or("cmux-windows"), &body);
        println!("cmux-windows is not running; showed a Windows toast instead.");
    }
}

fn run_gui() {
    let (notify_tx, notify_rx) = mpsc::channel();
    let port = Config::load().notify_port;
    notify_server::spawn(port, notify_tx);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("cmux")
            .with_inner_size([1280.0, 800.0]),
        // 2026-11-29: wgpu/DirectX crasha no arranque neste PC
        // (0xC0000005 em vertdll.dll). OpenGL (glow) evita esse caminho.
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let result = eframe::run_native(
        "cmux-windows",
        options,
        Box::new(|cc| Ok(Box::new(CmuxApp::new(cc, notify_rx)))),
    );
    if let Err(e) = result {
        eprintln!("cmux-windows: failed to start: {e}");
        std::process::exit(1);
    }
}
