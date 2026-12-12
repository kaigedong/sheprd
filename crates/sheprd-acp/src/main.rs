//! `herdr-acp`: runs an ACP agent in a terminal pane, draws the conversation
//! there, and lets Sheprd attach to it.

mod agent_auth;
mod agents;
mod app;
mod attach;
mod briefs;
mod claude;
mod cli;
mod codex;
mod context;
mod credit;
mod display;
mod error;
mod files;
mod find;
mod harness;
mod herdr;
mod history;
mod known;
mod library;
mod locks;
mod mcp;
mod mirror;
#[cfg(feature = "integration-test")]
mod mockup;
mod multiplex;
mod observe;
mod pi;
mod pictures;
mod process;
mod project;
mod pull_requests;
mod rail_mcp;
mod relay;
mod restore;
mod resume;
mod rpc;
mod session;
mod session_helpers;
mod signing;
mod steer_hook;
mod t3;
mod thread_mcp;
mod traces;
mod tui;

use std::process::ExitCode;

pub(crate) use error::{Error, Result};

fn main() -> ExitCode {
    match cli::parse(std::env::args_os().skip(1)) {
        Ok(cli::Parsed::Help) => {
            print!("{}", cli::HELP);
            #[cfg(feature = "integration-test")]
            println!(
                "\nTest chats:\n  sheprd-acp mockup FILE    Stream scripted replies from a JSON fixture (mockup --headless FILE for attach clients)"
            );
            ExitCode::SUCCESS
        }
        Ok(cli::Parsed::Version) => {
            println!("sheprd-acp {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(cli::Parsed::Display(command)) => match display::run(command) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::Agents { json }) => {
            let path = agents::search_path(
                std::env::var_os("PATH").as_deref(),
                std::env::home_dir().as_deref(),
            );
            let installed = agents::installed(Some(&path));
            if json {
                let report = known::inventory(installed, known::dir().as_deref());
                match serde_json::to_string(&report) {
                    Ok(text) => {
                        println!("{text}");
                        ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("sheprd-acp: {error:#}");
                        ExitCode::FAILURE
                    }
                }
            } else {
                for agent in installed {
                    println!("{agent}");
                }
                ExitCode::SUCCESS
            }
        }
        Ok(cli::Parsed::Connect(id)) => match relay::run(&id) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::Multiplex) => match multiplex::run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::Restore(id)) => match restore::core::run(id) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::Session(command)) => {
            let discover = matches!(command, session_helpers::Command::Discover { .. });
            match session_helpers::run(command) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("sheprd-acp: {error:#}");
                    ExitCode::from(session_helpers::exit_code(discover, &error))
                }
            }
        }
        Ok(cli::Parsed::Library(command)) => match library::run(command) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::Traces(command)) => match traces::run(command) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::ThreadMcp(id)) => match thread_mcp::run(id) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::RailMcp(id)) => match rail_mcp::run(id) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::SteerPop(options)) => match steer_hook::run_pop(options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::SteerInstall(options)) => match steer_hook::install::run(options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::Mirror(options)) => match mirror::run(options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::T3(options)) => match t3::run(options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Ok(cli::Parsed::Observe(options)) => match observe::run(options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        #[cfg(feature = "integration-test")]
        Ok(cli::Parsed::Mockup { file, headless }) => {
            mockup_result(mockup::launch(&file, headless))
        }
        #[cfg(feature = "integration-test")]
        Ok(cli::Parsed::MockupServe(path)) => mockup_result(mockup::serve(&path)),
        Ok(cli::Parsed::Run(options)) => match app::run(options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sheprd-acp: {error:#}");
                ExitCode::FAILURE
            }
        },
        Err(error) => {
            eprintln!("sheprd-acp: {error}\n\nRun `sheprd-acp --help` for usage.");
            ExitCode::from(2)
        }
    }
}

#[cfg(feature = "integration-test")]
fn mockup_result(result: anyhow::Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sheprd-acp mockup: {error:#}");
            ExitCode::FAILURE
        }
    }
}
