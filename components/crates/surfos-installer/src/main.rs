// SPDX-License-Identifier: Apache-2.0

#![cfg_attr(not(windows), forbid(unsafe_code))]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use surfos_common::attest;
use surfos_installer::image::{self, ImageManifest};
use surfos_installer::machine::{self, Machine};
use surfos_installer::stage::{self, StageRequest};
use surfos_installer::{
    apply_wipe, authorize_wipe, efi_removal_plan, issue_token, target_holds_root, wipe_plan,
    LiveDisk, Mode, PRODUCT,
};

#[derive(Parser)]
#[command(name = "surfos-installer", about = "SurfOS download and install flow")]
struct Cli {
    /// Write the disk. Without this flag the command only prints the plan.
    #[arg(long)]
    execute: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Print hardware compatibility. This does not change the computer.
    Check,
    /// Verify an image file against a signed manifest.
    Verify {
        manifest: PathBuf,
        image: PathBuf,
        #[arg(long)]
        key: PathBuf,
    },
    /// Show or run the erase plan. The phrase must be ERASE.
    Wipe {
        #[arg(long)]
        phrase: String,
        #[arg(long)]
        disk: String,
        #[arg(long)]
        serial: String,
        #[arg(long)]
        efi: Option<PathBuf>,
    },
    /// Stage a boot entry or a removable disk after the same confirmation.
    Stage {
        #[arg(long)]
        phrase: String,
        #[arg(long)]
        disk: String,
        #[arg(long)]
        serial: String,
        #[arg(long)]
        image: PathBuf,
        /// Removable whole disk. Omit to stage a boot entry instead.
        #[arg(long)]
        usb: Option<String>,
        /// Where to write the confirmation token after an execute confirmation.
        #[arg(long)]
        token: Option<PathBuf>,
    },
    /// Sign a manifest. The key is read from SURFOS_SIGNING_KEY and is never printed.
    Sign {
        manifest: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let mode = Mode::from_execute_flag(cli.execute);
    match cli.cmd {
        Cmd::Check => check(),
        Cmd::Verify {
            manifest,
            image,
            key,
        } => verify(&manifest, &image, &key),
        Cmd::Wipe {
            phrase,
            disk,
            serial,
            efi,
        } => wipe(mode, &phrase, &disk, &serial, efi.as_deref()),
        Cmd::Stage {
            phrase,
            disk,
            serial,
            image,
            usb,
            token,
        } => stage(
            mode,
            &phrase,
            &disk,
            &serial,
            &image,
            usb.as_deref(),
            token.as_deref(),
        ),
        Cmd::Sign { manifest, output } => sign(&manifest, &output),
    }
}

fn check() -> ExitCode {
    let machine = collect_machine();
    let report = machine::compatibility(&machine);
    println!("{PRODUCT}");
    for finding in &report.findings {
        let state = if finding.ok { "ok" } else { "no" };
        println!("{state}\t{}\t{}", finding.id, finding.detail);
    }
    if report.compatible {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    }
}

fn collect_machine() -> Machine {
    #[cfg(windows)]
    {
        machine::collect_windows()
    }
    #[cfg(not(windows))]
    {
        let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        Machine {
            uefi: Path::new("/sys/firmware/efi").is_dir(),
            bits: usize::BITS,
            ram_bytes: machine::parse_meminfo_bytes(&meminfo).unwrap_or(0),
            secure_boot: fs::read(
                "/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c",
            )
            .ok()
            .and_then(|bytes| {
                if bytes.len() < 5 {
                    None
                } else {
                    Some(bytes[4] == 1)
                }
            }),
            disks: Vec::new(),
            external: Vec::new(),
        }
    }
}

fn verify(manifest_path: &Path, image: &Path, key_path: &Path) -> ExitCode {
    let outcome = (|| {
        let manifest = read_manifest(manifest_path)?;
        let key = read_public(key_path)?;
        image::verify_file(image, &manifest, &key)
    })();
    match outcome {
        Ok(()) => {
            println!("verified");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(1)
        }
    }
}

fn wipe(mode: Mode, phrase: &str, disk: &str, serial: &str, efi: Option<&Path>) -> ExitCode {
    let mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
    if target_holds_root(&mounts, disk) {
        eprintln!("refusing to wipe the disk that holds the running system");
        return ExitCode::from(2);
    }
    let auth = match authorize_wipe(phrase, &[disk.to_string()], &[serial.to_string()], mode) {
        Ok(auth) => auth,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    };
    println!("{}", surfos_installer::ERASE_WARNING);
    for step in wipe_plan(auth.targets()) {
        println!("{} {}", step.program, step.args.join(" "));
    }
    if let Some(path) = efi {
        let text = fs::read_to_string(path).unwrap_or_default();
        for step in efi_removal_plan(&text) {
            println!("{} {}", step.program, step.args.join(" "));
        }
    }
    if auth.dry_run() {
        println!("dry-run");
        return ExitCode::SUCCESS;
    }
    if std::env::var("SURFOS_INSTALL_EXECUTE").ok().as_deref() != Some("1") {
        eprintln!("refusing to write; export SURFOS_INSTALL_EXECUTE=1 after you have typed ERASE");
        return ExitCode::from(2);
    }
    let mut live = match LiveDisk::open(&auth) {
        Ok(live) => live,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    };
    match apply_wipe(&auth, &mut live) {
        Ok(report) if report.written => {
            println!("wrote");
            ExitCode::SUCCESS
        }
        Ok(_) => {
            println!("dry-run");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(2)
        }
    }
}

fn stage(
    mode: Mode,
    phrase: &str,
    disk: &str,
    serial: &str,
    image: &Path,
    usb: Option<&str>,
    token_path: Option<&Path>,
) -> ExitCode {
    let auth = match authorize_wipe(phrase, &[disk.to_string()], &[serial.to_string()], mode) {
        Ok(auth) => auth,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    };
    let request = match usb {
        Some(device) => StageRequest::Usb {
            device: device.to_string(),
            image: image.display().to_string(),
        },
        None => StageRequest::BootEntry {
            image: image.display().to_string(),
        },
    };
    let plan = match stage::stage_plan(&request, auth.targets()) {
        Ok(plan) => plan,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    };
    for step in &plan {
        println!("{}\t{}", step.action, step.target);
    }
    if auth.dry_run() {
        println!("dry-run");
        return ExitCode::SUCCESS;
    }
    if std::env::var("SURFOS_INSTALL_EXECUTE").ok().as_deref() != Some("1") {
        eprintln!("refusing to stage; export SURFOS_INSTALL_EXECUTE=1 after you have typed ERASE");
        return ExitCode::from(2);
    }
    let token = match issue_token(&auth) {
        Ok(token) => token,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    };
    if let Some(device) = usb {
        if let Err(err) = stage::write_usb_image(device, image) {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    }
    if let Some(path) = token_path {
        match serde_json::to_string_pretty(&token) {
            Ok(json) => {
                if fs::write(path, json + "\n").is_err() {
                    eprintln!("could not write the confirmation token");
                    return ExitCode::from(1);
                }
            }
            Err(err) => {
                eprintln!("{err}");
                return ExitCode::from(1);
            }
        }
    }
    println!("staged");
    ExitCode::SUCCESS
}

fn sign(manifest_path: &Path, output: &Path) -> ExitCode {
    let key = match std::env::var("SURFOS_SIGNING_KEY") {
        Ok(value) => value,
        Err(_) => {
            eprintln!(
                "Set SURFOS_SIGNING_KEY to 64 hex characters. Do not pass it as an argument."
            );
            return ExitCode::from(2);
        }
    };
    let secret = match attest::parse_hex_fixed::<32>(key.trim()) {
        Ok(secret) => secret,
        Err(_) => {
            eprintln!("SURFOS_SIGNING_KEY must be 64 hex characters.");
            return ExitCode::from(2);
        }
    };
    let manifest = match read_manifest(manifest_path) {
        Ok(manifest) => manifest,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(1);
        }
    };
    match image::sign_manifest(&secret, &manifest) {
        Ok(signature) => {
            if fs::write(output, format!("{signature}\n")).is_err() {
                eprintln!("could not write the signature");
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

fn read_manifest(path: &Path) -> Result<ImageManifest, surfos_installer::InstallError> {
    let text = fs::read(path).map_err(|_| surfos_installer::InstallError::Io)?;
    serde_json::from_slice(&text).map_err(|_| surfos_installer::InstallError::Signature)
}

fn read_public(path: &Path) -> Result<[u8; 32], surfos_installer::InstallError> {
    let text = fs::read_to_string(path).map_err(|_| surfos_installer::InstallError::Io)?;
    attest::parse_hex_fixed(text.trim()).map_err(|_| surfos_installer::InstallError::Signature)
}
