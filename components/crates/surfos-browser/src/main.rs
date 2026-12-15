// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

use clap::Parser;
use surfos_browser::{
    browser_card, destroy_session, persistent_session, prepare_session, sandbox_argv,
    state_from_paths, style_from_colorscheme, style_from_marker, BrowserState, LaunchPlan,
    ENGINE_PATH, UBLOCK_PATH,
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
    #[arg(long, default_value = "/usr/share/surfos/browser/source")]
    share: PathBuf,
    #[arg(long, default_value = ENGINE_PATH)]
    engine: PathBuf,
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    urls: Vec<String>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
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
        engine: cli.engine.clone(),
        session_dir: session.clone(),
        downloads,
        ro_binds,
        sockets,
        dri: Path::new("/dev/dri").is_dir(),
        urls: cli.urls.clone(),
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
            return launch(&cli, &session, plan.downloads.as_deref(), &css, relaunch);
        }
    }
    launch(&cli, &session, plan.downloads.as_deref(), &css, argv)
}

fn launch(
    cli: &Cli,
    session: &Path,
    downloads: Option<&Path>,
    css: &str,
    argv: Vec<String>,
) -> ExitCode {
    if !cli.engine.is_file() {
        eprintln!(
            "SurfOS Browser engine is not installed at {}. The overlay and recipe are on this image; a full Gecko compile has not been packaged.",
            cli.engine.display()
        );
        return ExitCode::from(1);
    }
    if !Path::new("/usr/bin/bwrap").is_file() {
        eprintln!("confinement helper is not installed");
        return ExitCode::from(1);
    }
    if prepare_session(session, css).is_err() {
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
