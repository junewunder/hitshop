mod build;
mod cases;
mod cli;
mod demo;
#[cfg(unix)]
mod factory;
mod files;
mod history;
mod host;
mod images;
mod pose;
mod quality;
mod runtime;
mod tas;
mod workspace;

use std::process::ExitCode;

#[cfg(unix)]
fn main() -> ExitCode {
    if let Some(result) = cli::workshop_help() {
        return result;
    }
    match factory::factory() {
        Ok(factory) => factory.main(wf::revision!()),
        Err(error) => {
            eprintln!("Cannot start Hitshop: {error:#}");
            ExitCode::FAILURE
        }
    }
}

// Upstream WFactory uses Unix process APIs. Keep the native Mod Kit path
// available on Windows with exactly the same command definitions and handlers.
#[cfg(windows)]
fn main() -> ExitCode {
    cli::windows()
}
