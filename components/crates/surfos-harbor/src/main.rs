// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use clap::{Parser, Subcommand};
use surfos_harbor::{
    find_app, load_catalog, load_public_keys, plan_install, plan_launch, verify_catalog,
    InstallPlan,
};

#[derive(Parser)]
#[command(name = "surfos-harbor", about = "SurfOS application catalog")]
struct Cli {
    #[arg(long, default_value = "/usr/share/surfos/catalog.json")]
    catalog: PathBuf,
    #[arg(long, default_value = "/usr/share/surfos/catalog.json.sig")]
    signature: PathBuf,
    #[arg(long, default_value = "/usr/share/surfos/keys")]
    keys: PathBuf,
    /// Allow upstream binaries on a re-provisioned developer image only.
    #[arg(long, default_value = "/usr/lib/surfos/developer-mode")]
    developer_marker: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    List,
    Install {
        id: String,
    },
    Launch {
        id: String,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Sign a catalog. The secret is read from SURFOS_SIGNING_KEY (64 hex chars) and is never printed.
    Sign {
        #[arg(long)]
        output: PathBuf,
    },
}

fn read_catalog(cli: &Cli, signed: bool) -> Result<surfos_harbor::Catalog, String> {
    let bytes = fs::read(&cli.catalog).map_err(|err| err.to_string())?;
    if signed {
        let signature = fs::read_to_string(&cli.signature)
            .map_err(|_| "missing catalog signature".to_string())?;
        let keys = load_public_keys(&cli.keys).map_err(|_| "no trusted catalog key".to_string())?;
        verify_catalog(&bytes, &signature, &keys).map_err(|err| err.to_string())
    } else {
        load_catalog(&bytes).map_err(|err| err.to_string())
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let developer = cli.developer_marker.is_file();
    match &cli.cmd {
        Cmd::List => match read_catalog(&cli, false) {
            Ok(catalog) => {
                for app in catalog.apps {
                    println!("{}\t{}\t{}", app.id, app.branding, app.summary);
                }
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("{err}");
                ExitCode::from(1)
            }
        },
        Cmd::Install { id } => {
            let id = id.clone();
            let catalog = match read_catalog(&cli, true) {
                Ok(catalog) => catalog,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            let app = match find_app(&catalog, &id) {
                Ok(app) => app,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            match plan_install(app, developer) {
                Ok(InstallPlan::Flatpak { install, tighten }) => {
                    if run(&install).is_err() || run(&tighten).is_err() {
                        return ExitCode::from(1);
                    }
                    println!("installed {}", app.name);
                    ExitCode::SUCCESS
                }
                Ok(InstallPlan::RebuildRequired { id }) => {
                    eprintln!(
                        "{id} has to be rebuilt with SurfOS branding before it can be installed"
                    );
                    ExitCode::from(2)
                }
                Ok(InstallPlan::System { id }) => {
                    println!("{id} is already part of the system image");
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("{err}");
                    ExitCode::from(1)
                }
            }
        }
        Cmd::Sign { output } => sign_catalog(&cli.catalog, output),
        Cmd::Launch { id, args } => {
            let id = id.clone();
            let args = args.clone();
            let catalog = match read_catalog(&cli, false) {
                Ok(catalog) => catalog,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            let app = match find_app(&catalog, &id) {
                Ok(app) => app,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            let existing = bins_on_path(&app.system_bins);
            match plan_launch(app, &existing, developer, &args) {
                Ok(argv) => {
                    let status = Command::new(&argv[0]).args(&argv[1..]).status();
                    match status {
                        Ok(status) if status.success() => ExitCode::SUCCESS,
                        Ok(status) => ExitCode::from(status.code().unwrap_or(1) as u8),
                        Err(err) => {
                            eprintln!("{err}");
                            ExitCode::from(1)
                        }
                    }
                }
                Err(err) => {
                    eprintln!("{err}");
                    ExitCode::from(2)
                }
            }
        }
    }
}

fn sign_catalog(catalog: &std::path::Path, output: &std::path::Path) -> ExitCode {
    let Some(secret_hex) = std::env::var_os("SURFOS_SIGNING_KEY") else {
        eprintln!("SURFOS_SIGNING_KEY is not set");
        return ExitCode::from(2);
    };
    let secret_hex = secret_hex.to_string_lossy();
    let secret: [u8; 32] = match surfos_common::attest::parse_hex_fixed(secret_hex.trim()) {
        Ok(secret) => secret,
        Err(_) => {
            eprintln!("SURFOS_SIGNING_KEY must be 32 bytes of hex");
            return ExitCode::from(2);
        }
    };
    if secret == surfos_common::attest::TEST_SEED {
        eprintln!("refusing the public test seed");
        return ExitCode::from(2);
    }
    let bytes = match fs::read(catalog) {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(1);
        }
    };
    match surfos_common::attest::sign(&secret, &bytes) {
        Ok(signature) => {
            if let Err(err) = fs::write(output, hex::encode(signature)) {
                eprintln!("{err}");
                return ExitCode::from(1);
            }
            println!("wrote {}", output.display());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(1)
        }
    }
}

fn bins_on_path(names: &[String]) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let path = std::env::var_os("PATH").unwrap_or_default();
    for name in names {
        for dir in std::env::split_paths(&path) {
            if dir.join(name).is_file() {
                found.insert(name.clone());
            }
        }
    }
    found
}

fn run(argv: &[String]) -> Result<(), ()> {
    let status = Command::new(&argv[0])
        .args(&argv[1..])
        .status()
        .map_err(|_| ())?;
    if status.success() {
        Ok(())
    } else {
        Err(())
    }
}
