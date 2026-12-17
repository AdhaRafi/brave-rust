#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use brave_rust::app;
use brave_rust::config::AppConfig;

fn main() {
    let config = AppConfig::from_args();
    if let Err(err) = app::run(config) {
        eprintln!("brave-rust failed to start: {err}");
        std::process::exit(1);
    }
}
