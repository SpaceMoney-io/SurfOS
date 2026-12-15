// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use clap::{Parser, Subcommand};
use surfos_common::parse_version;
use surfos_tide::{
    accept_staged_digest, bootc_argv, curl_argv, load_channel, overlay_allowed, overlay_argv,
    plan_health, plan_upgrade, verify_manifest, Plan,
};

#[derive(Parser)]
#[command(name = "surfos-tide", about = "SurfOS signed updates")]
struct Cli {
    #[arg(long, default_value = "/usr/share/surfos/channel.toml")]
    channel: PathBuf,
    #[arg(long, default_value = "/usr/share/surfos/keys")]
    keys: PathBuf,
    #[arg(long, default_value = "/usr/lib/surfos/developer-mode")]
    developer_marker: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Verify a local manifest and print the plan. Does not reboot.
    Plan {
        manifest: PathBuf,
        signature: PathBuf,
        #[arg(long, default_value = "0.1.0")]
        current: String,
    },
    /// Fetch the configured manifest with curl over HTTPS, then plan.
    Fetch {
        #[arg(long, default_value = "/var/lib/surfos/tide/manifest.json")]
        dest: PathBuf,
    },
    /// Apply a previously planned upgrade after the staged digest matches.
    Apply {
        manifest: PathBuf,
        signature: PathBuf,
        #[arg(long, default_value = "0.1.0")]
        current: String,
        #[arg(long)]
        staged_digest: Option<String>,
    },
    /// Roll back when boot health failed.
    Rollback,
    /// Start a transient overlay. Refuses to run unless this image is a developer image.
    Overlay,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let channel_path = cli.channel.clone();
    let keys = cli.keys.clone();
    let developer_marker = cli.developer_marker.clone();
    match cli.cmd {
        Cmd::Plan {
            manifest,
            signature,
            current,
        } => match build_plan(&channel_path, &keys, &manifest, &signature, &current) {
            Ok(plan) => {
                println!("{plan:?}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("{err}");
                ExitCode::from(1)
            }
        },
        Cmd::Fetch { dest } => {
            let channel_text = match fs::read_to_string(&channel_path) {
                Ok(text) => text,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            let channel = match load_channel(&channel_text) {
                Ok(channel) => channel,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            if let Some(parent) = dest.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let argv = match curl_argv(&channel.manifest_url, &dest.display().to_string()) {
                Ok(argv) => argv,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            match Command::new(&argv[0]).args(&argv[1..]).status() {
                Ok(status) if status.success() => ExitCode::SUCCESS,
                Ok(_) => {
                    eprintln!("update manifest is unreachable; staying on the current image");
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("{err}");
                    ExitCode::SUCCESS
                }
            }
        }
        Cmd::Apply {
            manifest,
            signature,
            current,
            staged_digest,
        } => {
            let plan = match build_plan(&channel_path, &keys, &manifest, &signature, &current) {
                Ok(plan) => plan,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            if let (Plan::Upgrade { digest, .. }, Some(staged)) = (&plan, staged_digest.as_deref())
            {
                if let Err(err) = accept_staged_digest(digest, staged) {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            }
            run_plan(&plan)
        }
        Cmd::Rollback => run_plan(&plan_health(false)),
        Cmd::Overlay => match overlay_allowed(developer_marker.is_file()) {
            Ok(()) => {
                let argv = overlay_argv();
                match Command::new(&argv[0]).args(&argv[1..]).status() {
                    Ok(status) if status.success() => ExitCode::SUCCESS,
                    Ok(_) => ExitCode::from(1),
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
        },
    }
}

fn build_plan(
    channel_path: &std::path::Path,
    keys_dir: &std::path::Path,
    manifest_path: &std::path::Path,
    signature_path: &std::path::Path,
    current: &str,
) -> Result<Plan, surfos_tide::TideError> {
    let channel = load_channel(
        &fs::read_to_string(channel_path)
            .map_err(|_| surfos_tide::TideError::Manifest("channel"))?,
    )?;
    let bytes = fs::read(manifest_path).map_err(|_| surfos_tide::TideError::Manifest("read"))?;
    let signature =
        fs::read_to_string(signature_path).map_err(|_| surfos_tide::TideError::Signature)?;
    let keys = surfos_harbor_keys(keys_dir)?;
    let manifest = verify_manifest(&bytes, signature.trim(), &keys)?;
    let current =
        parse_version(current).map_err(|_| surfos_tide::TideError::Manifest("version"))?;
    plan_upgrade(&channel, &manifest, &current)
}

fn surfos_harbor_keys(dir: &std::path::Path) -> Result<Vec<[u8; 32]>, surfos_tide::TideError> {
    let mut keys = Vec::new();
    let entries = fs::read_dir(dir).map_err(|_| surfos_tide::TideError::Signature)?;
    for entry in entries {
        let entry = entry.map_err(|_| surfos_tide::TideError::Signature)?;
        if !entry.file_name().to_string_lossy().ends_with(".pub") {
            continue;
        }
        let text =
            fs::read_to_string(entry.path()).map_err(|_| surfos_tide::TideError::Signature)?;
        if text.len() > 256 {
            return Err(surfos_tide::TideError::Signature);
        }
        keys.push(
            surfos_common::attest::parse_hex_fixed(text.trim())
                .map_err(|_| surfos_tide::TideError::Signature)?,
        );
    }
    if keys.is_empty() {
        return Err(surfos_tide::TideError::Signature);
    }
    Ok(keys)
}

fn run_plan(plan: &Plan) -> ExitCode {
    let Some(argv) = bootc_argv(plan) else {
        println!("already up to date");
        return ExitCode::SUCCESS;
    };
    match Command::new(&argv[0]).args(&argv[1..]).status() {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(1),
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(1)
        }
    }
}
