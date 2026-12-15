// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

use std::fs;
use std::io::{Read, Write};
use std::process::{Command, ExitCode};

use clap::{Parser, Subcommand};
use surfos_finder::{choose, parse_hub, parse_meminfo_mib, plan_download, FinderError, Hardware};

#[derive(Parser)]
#[command(
    name = "surfos-finder",
    about = "Find a local model that fits this machine"
)]
struct Cli {
    #[arg(long)]
    ram_mib: Option<u64>,
    #[arg(long)]
    vram_mib: Option<u64>,
    #[arg(long)]
    disk_free_mib: Option<u64>,
    /// JSON catalog. When omitted, the Hub is queried and a network failure stays offline.
    #[arg(long)]
    catalog: Option<std::path::PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show the best candidate. Does not download.
    Search,
    /// Download only after the owner passes --confirm.
    Choose {
        #[arg(long)]
        confirm: bool,
        #[arg(long)]
        dest: String,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let hardware = hardware_from(&cli);
    let bytes = match &cli.catalog {
        Some(path) => match fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) => {
                eprintln!("{err}");
                return ExitCode::from(1);
            }
        },
        None => match fetch_hub() {
            Ok(bytes) => bytes,
            Err(FinderError::Offline) => {
                println!("offline; no model was downloaded");
                return ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("{err}");
                return ExitCode::from(1);
            }
        },
    };
    let repos = match parse_hub(&bytes) {
        Ok(repos) => repos,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(1);
        }
    };
    let candidate = match choose(&repos, &hardware) {
        Ok(candidate) => candidate,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(1);
        }
    };
    match cli.cmd {
        Cmd::Search => {
            println!(
                "{}\t{}\t{}\t{} bytes\tlicense={}\tsha256={}",
                candidate.repo,
                candidate.file,
                candidate.format,
                candidate.size_bytes,
                candidate.license,
                candidate.sha256
            );
            ExitCode::SUCCESS
        }
        Cmd::Choose { confirm, dest } => match plan_download(&candidate, &dest, confirm) {
            Ok(plan) => {
                if !download_verified(&plan.url, &dest, &plan.sha256) {
                    return ExitCode::from(1);
                }
                let _ = Command::new(&plan.scan_argv[0])
                    .args(&plan.scan_argv[1..])
                    .status();
                let _ = Command::new(&plan.inspect_argv[0])
                    .args(&plan.inspect_argv[1..])
                    .status();
                if let Some(parent) = std::path::Path::new(&dest).parent() {
                    let _ = fs::create_dir_all(parent);
                    let env_path = parent.join("model.env");
                    let _ = fs::write(env_path, &plan.runtime_env);
                }
                println!("{}", plan.runtime_env);
                ExitCode::SUCCESS
            }
            Err(FinderError::Unconfirmed) => {
                eprintln!("owner confirmation is required before download");
                ExitCode::from(2)
            }
            Err(err) => {
                eprintln!("{err}");
                ExitCode::from(1)
            }
        },
    }
}

fn hardware_from(cli: &Cli) -> Hardware {
    Hardware {
        ram_mib: cli.ram_mib.unwrap_or_else(|| {
            fs::read_to_string("/proc/meminfo")
                .ok()
                .and_then(|text| parse_meminfo_mib(&text))
                .unwrap_or(0)
        }),
        vram_mib: cli.vram_mib.unwrap_or(0),
        disk_free_mib: cli.disk_free_mib.unwrap_or(0),
    }
}

fn fetch_hub() -> Result<Vec<u8>, FinderError> {
    let url = "https://huggingface.co/api/models?search=abliterated&sort=lastModified&direction=-1&limit=20";
    let output = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--max-time",
            "20",
            url,
        ])
        .output()
        .map_err(|_| FinderError::Offline)?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(FinderError::Offline)
    }
}

fn download_verified(url: &str, dest: &str, expected: &str) -> bool {
    let status = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--max-time",
            "600",
            "--output",
            dest,
            url,
        ])
        .status();
    if !matches!(status, Ok(code) if code.success()) {
        eprintln!("download failed");
        return false;
    }
    let mut file = match fs::File::open(dest) {
        Ok(file) => file,
        Err(err) => {
            eprintln!("{err}");
            return false;
        }
    };
    let hasher = sha2_hex(&mut file);
    if hasher != expected {
        eprintln!("checksum mismatch");
        let _ = fs::remove_file(dest);
        return false;
    }
    let _ = writeln!(std::io::stdout(), "sha256 {hasher}");
    true
}

fn sha2_hex(reader: &mut impl Read) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    let mut buf = [0_u8; 8192];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(_) => break,
        }
    }
    format!("{:x}", hasher.finalize())
}
