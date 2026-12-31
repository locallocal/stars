#![cfg_attr(not(feature = "desktop"), allow(dead_code, unused_imports))]
mod agents;
mod bots;
mod cli;
mod collaboration;
mod context;
mod engine;
#[cfg(feature = "desktop")]
mod extensions;
mod hosts;
mod integrations;
mod jobs;
mod languages;
mod ledger;
mod notes;
mod preview;
mod projects;
mod pty;
mod race;
mod recipe;
mod redaction;
mod remote;
mod runs;
mod session;
mod store;
mod telemetry;
mod terminal_settings;
mod transcript;
#[cfg(feature = "desktop")]
mod ui;
mod vt;

fn main() {
    if let Some(result) = cli::entry() {
        match result {
            Ok(out) => println!("{out}"),
            Err(e) => {
                eprintln!("stars · {e:#}");
                std::process::exit(1);
            }
        }
        return;
    }
    #[cfg(feature = "desktop")]
    ui::run();
    #[cfg(not(feature = "desktop"))]
    {
        eprintln!("请使用 stars daemon 或 stars --help");
        std::process::exit(2);
    }
}
