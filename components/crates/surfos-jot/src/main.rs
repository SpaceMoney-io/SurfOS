// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

use std::env;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use surfos_jot::{read_text, write_text};

#[derive(Parser)]
#[command(name = "surfos-jot", about = "Plain text notes")]
struct Cli {
    #[arg(long)]
    home: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    Show {
        path: PathBuf,
    },
    /// Replace a file with the text on standard input.
    Save {
        path: PathBuf,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let home = cli.home.unwrap_or_else(|| {
        env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
    });
    match cli.cmd {
        Cmd::Show { path } => match read_text(&home, &path) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("{err}");
                ExitCode::from(1)
            }
        },
        Cmd::Save { path } => {
            let mut text = String::new();
            if io::stdin().read_to_string(&mut text).is_err() {
                eprintln!("could not read standard input");
                return ExitCode::from(1);
            }
            match write_text(&home, &path, &text) {
                Ok(saved) => {
                    let _ = writeln!(io::stderr(), "saved {}", saved.display());
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("{err}");
                    ExitCode::from(1)
                }
            }
        }
    }
}
