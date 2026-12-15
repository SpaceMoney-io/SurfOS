// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use surfos_helm::{apply_change, from_toml, locked_catalog, to_toml, HelmError, Preferences};

#[derive(Parser)]
#[command(name = "surfos-helm", about = "SurfOS settings")]
struct Cli {
    #[arg(long)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    Show,
    Locks,
    Set { key: String, value: String },
}

fn config_path(explicit: Option<PathBuf>) -> PathBuf {
    explicit.unwrap_or_else(|| {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join(".config/surfos/helm.toml")
    })
}

fn load(path: &std::path::Path) -> Result<Preferences, HelmError> {
    match fs::read_to_string(path) {
        Ok(text) => from_toml(&text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Preferences::default()),
        Err(_) => Err(HelmError::Io),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Locks => {
            for key in locked_catalog() {
                println!("{key}");
            }
            ExitCode::SUCCESS
        }
        Cmd::Show => {
            let path = config_path(cli.config);
            match load(&path) {
                Ok(prefs) => match to_toml(&prefs) {
                    Ok(text) => {
                        print!("{text}");
                        ExitCode::SUCCESS
                    }
                    Err(err) => {
                        eprintln!("{err}");
                        ExitCode::from(1)
                    }
                },
                Err(err) => {
                    eprintln!("{err}");
                    ExitCode::from(1)
                }
            }
        }
        Cmd::Set { key, value } => {
            let path = config_path(cli.config);
            let mut prefs = match load(&path) {
                Ok(prefs) => prefs,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            if let Err(err) = apply_change(&mut prefs, &key, &value) {
                eprintln!("{err}");
                return if matches!(err, HelmError::Locked(_)) {
                    ExitCode::from(2)
                } else {
                    ExitCode::from(1)
                };
            }
            if let Some(parent) = path.parent() {
                if let Err(err) = fs::create_dir_all(parent) {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            }
            match to_toml(&prefs) {
                Ok(text) => {
                    if let Err(err) = fs::write(&path, text) {
                        eprintln!("{err}");
                        return ExitCode::from(1);
                    }
                    println!("updated {key}");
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
