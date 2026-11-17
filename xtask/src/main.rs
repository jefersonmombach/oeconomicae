#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

mod layers;

use std::env;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(subcmd) = args.first().map(String::as_str) else {
        print_help();
        return ExitCode::FAILURE;
    };

    let res = match subcmd {
        "layers" => layers::check_layers(),
        "ci" => run_ci(),
        "wasm" => run_wasm(),
        "version" => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "-h" | "--help" | "help" => {
            print_help();
            Ok(())
        }
        other => Err(format!("unknown xtask subcommand `{other}`")),
    };

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn print_help() {
    println!(
        "Oeconomicae xtask\n\n\
         USAGE:\n  cargo xtask <SUBCOMMAND>\n\n\
         SUBCOMMANDS:\n  \
           layers    Verify L0..L6 crate dependency boundaries\n  \
           ci        Run fmt, clippy, unit tests, and layer checks\n  \
           wasm      Check workspace crates against wasm32-unknown-unknown\n  \
           version   Print workspace version"
    );
}

fn run_cmd(program: &str, args: &[&str]) -> Result<(), String> {
    let status = Command::new(program)
        .args(args)
        .status()
        .map_err(|e| format!("failed to run `{program}`: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("command `{program} {}` failed", args.join(" ")))
    }
}

fn run_ci() -> Result<(), String> {
    run_cmd("cargo", &["fmt", "--all", "--", "--check"])?;
    run_cmd(
        "cargo",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    run_cmd("cargo", &["test", "--workspace"])?;
    layers::check_layers()?;
    Ok(())
}

fn run_wasm() -> Result<(), String> {
    run_cmd(
        "cargo",
        &[
            "check",
            "--workspace",
            "--exclude",
            "xtask",
            "--target",
            "wasm32-unknown-unknown",
        ],
    )
}
