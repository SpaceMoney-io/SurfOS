// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

use clap::Parser;
use surfos_browser::{
    browser_card, destroy_session, launch_urls, persistent_session, prepare_session,
    resolve_engine, sandbox_argv, sign_bytes, state_from_paths, style_from_colorscheme,
    style_from_marker, verify_bytes, BrowserState, LaunchPlan, ENGINE_PATH, UBLOCK_PATH,
};

#[derive(Parser)]
#[command(name = "surfos-browser", about = "Launch SurfOS Browser")]
struct Cli {
    /// Fresh profile, destroyed when the window closes.
    #[arg(long)]
    disposable: bool,
    /// Print the protection state and exit.
    #[arg(long)]
    status: bool,
    /// Print the sandbox plan and exit.
    #[arg(long)]
    check: bool,
    /// Write an ed25519 signature of this file to stdout. The key is SURFOS_SIGNING_KEY.
    #[arg(long)]
    sign: Option<PathBuf>,
    /// Print the ed25519 public key for SURFOS_SIGNING_KEY.
    #[arg(long)]
    public_key: bool,
    /// Verify SURFOS_ENGINE_SIGNATURE against this file and SURFOS_ENGINE_PUBLIC_KEY.
    #[arg(long)]
    verify: Option<PathBuf>,
    #[arg(long, default_value = "/usr/share/surfos/browser/source")]
    share: PathBuf,
    #[arg(long, default_value = ENGINE_PATH)]
    engine: PathBuf,
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    urls: Vec<String>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if cli.public_key {
        return print_public_key();
    }
    if let Some(path) = &cli.sign {
        return sign_file(path);
    }
    if let Some(path) = &cli.verify {
        return verify_file(path);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let state = state_from_paths(
        &cli.share,
        &cli.engine,
        Path::new("/usr/bin/bwrap"),
        Path::new(UBLOCK_PATH),
    );
    if cli.status {
        print_status(&state);
    }
    let resolved = resolve_engine(&cli.engine, &[]);
    let Some((engine_path, fallback)) = resolved else {
        eprintln!("no browser binary is installed");
        return if cli.status && !cli.check {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        };
    };
    if fallback {
        eprintln!(
            "FALLBACK MODE: launching the distribution ESR package with SurfOS policies. This is not the SurfOS Browser build."
        );
    }
    let style = active_style(&home);
    let css = fs::read_to_string(cli.share.join("themes").join(&style).join("userChrome.css"))
        .unwrap_or_default();
    let session = if cli.disposable {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("surfos-browser-{nanos}-{}", std::process::id()))
    } else {
        persistent_session(&home)
    };
    let downloads = if cli.disposable {
        None
    } else {
        Some(home.join("Downloads"))
    };
    let mut ro_binds = Vec::new();
    for path in [
        "/etc/ssl",
        "/etc/pki",
        "/etc/ca-certificates",
        "/etc/fonts",
        "/etc/passwd",
        "/etc/group",
        "/etc/nsswitch.conf",
        "/etc/hosts",
        "/etc/localtime",
        "/etc/machine-id",
        "/var/lib/dbus/machine-id",
        "/etc/firefox/policies",
    ] {
        let path = PathBuf::from(path);
        if path.exists() {
            ro_binds.push((path.clone(), path));
        }
    }
    let mut sockets = Vec::new();
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        let runtime = PathBuf::from(runtime);
        if let Some(display) = std::env::var_os("WAYLAND_DISPLAY") {
            let socket = runtime.join(display);
            if socket.is_file() || socket.exists() {
                let name = socket
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "wayland-0".into());
                sockets.push((socket, PathBuf::from("/run/surfos-runtime").join(name)));
            }
        }
        for rel in ["pulse/native", "pipewire-0"] {
            let socket = runtime.join(rel);
            if socket.exists() {
                let name = Path::new(rel)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "socket".into());
                sockets.push((socket, PathBuf::from("/run/surfos-runtime").join(name)));
            }
        }
    }
    let plan = LaunchPlan {
        disposable: cli.disposable,
        session_dir: session.clone(),
        downloads,
        ro_binds,
        sockets,
        dri: Path::new("/dev/dri").is_dir(),
        engine: engine_path,
        urls: launch_urls(
            fallback,
            &format!("file://{}", cli.share.join("start.html").display()),
            &cli.urls,
        ),
    };
    let argv = match sandbox_argv(&plan) {
        Ok(argv) => argv,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(1);
        }
    };
    if cli.check {
        for arg in &argv {
            println!("{arg}");
        }
    }
    if cli.status || cli.check {
        return ExitCode::SUCCESS;
    }
    if let Some(resolv) = materialize_resolv(&session) {
        if let Ok(relaunch) = sandbox_argv(&LaunchPlan {
            ro_binds: {
                let mut binds = plan.ro_binds.clone();
                binds.push((resolv, PathBuf::from("/etc/resolv.conf")));
                binds
            },
            ..plan.clone()
        }) {
            return launch(
                &cli,
                &session,
                plan.downloads.as_deref(),
                &css,
                fallback,
                relaunch,
            );
        }
    }
    launch(
        &cli,
        &session,
        plan.downloads.as_deref(),
        &css,
        fallback,
        argv,
    )
}

fn launch(
    cli: &Cli,
    session: &Path,
    downloads: Option<&Path>,
    css: &str,
    fallback: bool,
    argv: Vec<String>,
) -> ExitCode {
    if !Path::new("/usr/bin/bwrap").is_file() {
        eprintln!("confinement helper is not installed");
        return ExitCode::from(1);
    }
    if prepare_session(session, css, fallback).is_err() {
        eprintln!("could not prepare the browser profile");
        return ExitCode::from(1);
    }
    if let Some(dir) = downloads {
        let _ = fs::create_dir_all(dir);
    }
    let status = Command::new(&argv[0]).args(&argv[1..]).status();
    if cli.disposable {
        let _ = destroy_session(session);
    }
    match status {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        Ok(status) => ExitCode::from(status.code().unwrap_or(1) as u8),
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(1)
        }
    }
}

fn signing_secret() -> Result<[u8; 32], ExitCode> {
    let Some(secret_hex) = std::env::var_os("SURFOS_SIGNING_KEY") else {
        eprintln!("SURFOS_SIGNING_KEY is not set");
        return Err(ExitCode::from(2));
    };
    match surfos_common::attest::parse_hex_fixed::<32>(secret_hex.to_string_lossy().trim()) {
        Ok(secret) => Ok(secret),
        Err(_) => {
            eprintln!("SURFOS_SIGNING_KEY must be 32 bytes of hex");
            Err(ExitCode::from(2))
        }
    }
}

fn print_public_key() -> ExitCode {
    let secret = match signing_secret() {
        Ok(secret) => secret,
        Err(code) => return code,
    };
    if secret == surfos_common::attest::TEST_SEED {
        eprintln!("refusing the public test seed");
        return ExitCode::from(2);
    }
    let public = surfos_common::attest::public_from_secret(&secret);
    println!("{}", hex_public(&public));
    ExitCode::SUCCESS
}

fn hex_public(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn sign_file(path: &Path) -> ExitCode {
    let secret = match signing_secret() {
        Ok(secret) => secret,
        Err(code) => return code,
    };
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(1);
        }
    };
    match sign_bytes(&secret, &bytes) {
        Ok(signature) => {
            println!("{signature}");
            ExitCode::SUCCESS
        }
        Err(_) => {
            eprintln!("refusing this signing key");
            ExitCode::from(2)
        }
    }
}

fn verify_file(path: &Path) -> ExitCode {
    let Some(public) = std::env::var_os("SURFOS_ENGINE_PUBLIC_KEY") else {
        eprintln!("SURFOS_ENGINE_PUBLIC_KEY is not set");
        return ExitCode::from(2);
    };
    let Some(signature) = std::env::var_os("SURFOS_ENGINE_SIGNATURE") else {
        eprintln!("SURFOS_ENGINE_SIGNATURE is not set");
        return ExitCode::from(2);
    };
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(1);
        }
    };
    match verify_bytes(
        public.to_string_lossy().trim(),
        &bytes,
        signature.to_string_lossy().trim(),
    ) {
        Ok(()) => {
            println!("signature ok");
            ExitCode::SUCCESS
        }
        Err(_) => {
            eprintln!("signature rejected");
            ExitCode::from(1)
        }
    }
}

fn print_status(state: &BrowserState) {
    let card = browser_card(state);
    println!("{}\n", card.limit);
    for row in card.rows {
        let mark = if row.ok { "ok" } else { "missing" };
        println!("{mark}\t{}\t{}", row.id, row.detail);
    }
}

fn active_style(home: &Path) -> String {
    let marker = home.join(".config/surfos-browser-style");
    if let Ok(text) = fs::read_to_string(&marker) {
        if let Some(id) = style_from_marker(&text) {
            return id.to_string();
        }
    }
    if let Ok(text) = fs::read_to_string(home.join(".config/kdeglobals")) {
        if let Some(id) = style_from_colorscheme(&text) {
            return id.to_string();
        }
    }
    "crest".into()
}

fn materialize_resolv(session: &Path) -> Option<PathBuf> {
    let text = fs::read("/etc/resolv.conf").ok()?;
    let dest = session.join("etc/resolv.conf");
    fs::create_dir_all(dest.parent()?).ok()?;
    fs::write(&dest, text).ok()?;
    Some(dest)
}
