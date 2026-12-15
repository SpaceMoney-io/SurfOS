// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

use std::env;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use clap::{Parser, Subcommand};
use surfos_drydock::{
    accept_destination, backup_argv, default_excludes, default_sources, require_password,
};

#[derive(Parser)]
#[command(name = "surfos-drydock", about = "Encrypted backups of your documents")]
struct Cli {
    #[arg(long)]
    home: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Print the backup command. The archive password stays in the environment.
    Plan { dest: PathBuf },
    /// Run restic. Set SURFOS_DRYDOCK_PASSWORD in the environment, not in the arguments.
    Run { dest: PathBuf },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let home = cli.home.clone().unwrap_or_else(|| {
        env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
    });
    let plan_only = matches!(cli.cmd, Cmd::Plan { .. });
    let dest = match cli.cmd {
        Cmd::Plan { dest } | Cmd::Run { dest } => dest,
    };
    let dest = match accept_destination(&home, &dest) {
        Ok(dest) => dest,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(1);
        }
    };
    let sources: Vec<_> = default_sources(&home)
        .into_iter()
        .filter(|p| p.is_dir())
        .collect();
    if sources.is_empty() {
        eprintln!("nothing to back up yet");
        return ExitCode::from(1);
    }
    let argv = match backup_argv("restic", &dest, &sources, &default_excludes()) {
        Ok(argv) => argv,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(1);
        }
    };
    if plan_only {
        println!("{}", argv.join(" "));
        return ExitCode::SUCCESS;
    }
    if let Err(err) = require_password(env::var("SURFOS_DRYDOCK_PASSWORD").ok().as_deref()) {
        eprintln!("{err}");
        return ExitCode::from(2);
    }
    let password = env::var("SURFOS_DRYDOCK_PASSWORD").unwrap_or_default();
    let status = Command::new(&argv[0])
        .args(&argv[1..])
        .env("RESTIC_PASSWORD", password)
        .status();
    match status {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(1),
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(1)
        }
    }
}
