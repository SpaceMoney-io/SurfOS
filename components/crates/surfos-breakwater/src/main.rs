// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::thread;
use std::time::Duration;

use clap::{Parser, Subcommand};
use surfos_breakwater::{
    append_event, crypttab_uses_encryption, dnf_countme_disabled, evaluate, handle,
    mount_is_readonly, new_download_names, now_unix, parse_secure_boot_efivar,
    parse_selinux_enforce, quarantine_file, radio_argv, read_events, scan_file, shadow_root_locked,
    untrusted_mark_argv, usb_rule, Event, Evidence, Request, Response, Verdict,
};

#[derive(Parser)]
#[command(name = "surfos-breakwater", about = "SurfOS security center")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    Posture,
    Scan {
        path: PathBuf,
    },
    Quarantine {
        path: PathBuf,
    },
    Events,
    UsbAllow {
        vendor: u16,
        product: u16,
        serial: String,
    },
    Watch {
        dir: PathBuf,
    },
    Serve,
    /// Read-only hardware report.
    Hardware,
    /// Read-only firmware report. This command never writes firmware.
    Firmware,
    /// Read-only device containment report.
    Contain,
    /// Write the Breakwater report page.
    Report {
        #[arg(long)]
        write: Option<PathBuf>,
    },
    /// Listen on the management-port decoy. Prints nothing about the host.
    Decoy,
    /// Turn the decoy off. It is on unless this marker exists.
    DecoyOff,
    /// Turn the decoy back on.
    DecoyOn,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Posture => {
            let posture = evaluate(&live_evidence());
            match serde_json::to_string_pretty(&posture) {
                Ok(text) => {
                    println!("{text}");
                    if posture.healthy {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(2)
                    }
                }
                Err(err) => {
                    eprintln!("{err}");
                    ExitCode::from(1)
                }
            }
        }
        Cmd::Scan { path } => scan_cli(&path),
        Cmd::Quarantine { path } => {
            let home = home_dir();
            let quarantine = home.join(".local/share/surfos/quarantine");
            match quarantine_file(&home, &quarantine, &path) {
                Ok(dest) => {
                    log_event("quarantine", &dest.display().to_string());
                    println!("{}", dest.display());
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("{err}");
                    ExitCode::from(1)
                }
            }
        }
        Cmd::Events => match read_events(&event_log(), 50) {
            Ok(events) => {
                for event in events {
                    println!("{}\t{}\t{}", event.time_unix, event.kind, event.detail);
                }
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("{err}");
                ExitCode::from(1)
            }
        },
        Cmd::UsbAllow {
            vendor,
            product,
            serial,
        } => match usb_rule(vendor, product, &serial) {
            Ok(rule) => {
                println!("{rule}");
                log_event("usb-allow", &rule);
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("{err}");
                ExitCode::from(2)
            }
        },
        Cmd::Watch { dir } => watch(&dir),
        Cmd::Serve => serve(),
        Cmd::Hardware => print_text(&hardware_text()),
        Cmd::Firmware => print_text(&firmware_text()),
        Cmd::Contain => print_text(&contain_text()),
        Cmd::Report { write } => report(&write),
        Cmd::Decoy => match surfos_breakwater::contain::serve_decoy() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("{err}");
                ExitCode::from(1)
            }
        },
        Cmd::DecoyOff => marker(true),
        Cmd::DecoyOn => marker(false),
    }
}

fn print_text(text: &str) -> ExitCode {
    println!("{text}");
    ExitCode::SUCCESS
}

fn hardware_text() -> String {
    let smart = command_stdout("smartctl", &["-H", "/dev/disk/by-path"]);
    let kernel = command_stdout("dmesg", &["--kernel", "--level=err,warn"]);
    let secure =
        if Path::new("/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c")
            .exists()
        {
            surfos_breakwater::hardware::Tri::Present
        } else {
            surfos_breakwater::hardware::Tri::Unknown
        };
    let tpm = if Path::new("/dev/tpmrm0").exists() {
        surfos_breakwater::hardware::Tri::Present
    } else {
        surfos_breakwater::hardware::Tri::Unknown
    };
    let report = surfos_breakwater::hardware::report_from_parts(
        surfos_breakwater::hardware::HardwareInputs {
            smart: &smart,
            thermals: &[],
            battery_percent: None,
            charge_full: None,
            charge_design: None,
            kernel: &kernel,
            secure_boot: secure,
            tpm,
            memory_scheduled: Path::new("/var/lib/surfos/memory-test.requested").exists(),
        },
    );
    serde_json::to_string_pretty(&report).unwrap_or_else(|_| report.honest_limit.to_string())
}

fn firmware_text() -> String {
    let vendor =
        fs::read_to_string("/sys/class/dmi/id/sys_vendor").unwrap_or_else(|_| "unknown".into());
    let product =
        fs::read_to_string("/sys/class/dmi/id/product_name").unwrap_or_else(|_| "unknown".into());
    let hsi = command_stdout("fwupdmgr", &["security", "--json"]);
    let attrs = surfos_breakwater::firmware::parse_hsi(&hsi);
    let pci = command_stdout("lspci", &[]);
    let (me, psp) = surfos_breakwater::firmware::engine_status(&pci);
    let report = surfos_breakwater::firmware::describe(
        vendor.trim(),
        product.trim(),
        &[],
        me,
        psp,
        surfos_breakwater::firmware::bios_write_protect(&attrs),
    );
    serde_json::to_string_pretty(&report).unwrap_or_else(|_| report.honest_limit.to_string())
}

fn contain_text() -> String {
    let snapshot = live_snapshot();
    let report = surfos_breakwater::contain::report_from(&snapshot);
    serde_json::to_string_pretty(&report).unwrap_or_else(|_| report.honest_limit.to_string())
}

fn live_snapshot() -> surfos_breakwater::contain::Snapshot {
    surfos_breakwater::contain::Snapshot {
        cmdline: fs::read_to_string("/proc/cmdline").unwrap_or_default(),
        usbguard_rules: fs::read_to_string("/etc/usbguard/rules.conf").unwrap_or_default(),
        bolt_config: fs::read_to_string("/var/lib/boltd/boltd.conf")
            .or_else(|_| fs::read_to_string("/usr/lib/surfos/boltd.conf"))
            .unwrap_or_default(),
        pci: command_stdout("lspci", &[]),
        iommu_groups: Vec::new(),
        usb_devices: Vec::new(),
        decoy_disabled: Path::new("/var/lib/surfos/decoy-disabled").exists(),
    }
}

fn report(write: &Option<PathBuf>) -> ExitCode {
    let kernel = command_stdout("dmesg", &["--level=err"]);
    let hardware = surfos_breakwater::hardware::report_from_parts(
        surfos_breakwater::hardware::HardwareInputs {
            smart: "",
            thermals: &[],
            battery_percent: None,
            charge_full: None,
            charge_design: None,
            kernel: &kernel,
            secure_boot: surfos_breakwater::hardware::Tri::Unknown,
            tpm: surfos_breakwater::hardware::Tri::Unknown,
            memory_scheduled: Path::new("/var/lib/surfos/memory-test.requested").exists(),
        },
    );
    let vendor =
        fs::read_to_string("/sys/class/dmi/id/sys_vendor").unwrap_or_else(|_| "unknown".into());
    let product =
        fs::read_to_string("/sys/class/dmi/id/product_name").unwrap_or_else(|_| "unknown".into());
    let pci = command_stdout("lspci", &[]);
    let (me, psp) = surfos_breakwater::firmware::engine_status(&pci);
    let hsi = surfos_breakwater::firmware::parse_hsi(&command_stdout(
        "fwupdmgr",
        &["security", "--json"],
    ));
    let firmware = surfos_breakwater::firmware::describe(
        vendor.trim(),
        product.trim(),
        &[],
        me,
        psp,
        surfos_breakwater::firmware::bios_write_protect(&hsi),
    );
    let containment = surfos_breakwater::contain::report_from(&live_snapshot());
    let browser = browser_card();
    let text =
        surfos_breakwater::report::render_text(&hardware, &firmware, &containment, &[], &browser);
    let html =
        surfos_breakwater::report::render_html(&hardware, &firmware, &containment, &[], &browser);
    println!("{text}");
    if let Some(path) = write {
        if fs::write(path, html).is_err() {
            eprintln!("could not write the report");
            return ExitCode::from(1);
        }
    }
    ExitCode::SUCCESS
}

fn marker(disable: bool) -> ExitCode {
    let path = PathBuf::from("/var/lib/surfos/decoy-disabled");
    let result = if disable {
        fs::create_dir_all("/var/lib/surfos").and_then(|_| fs::write(&path, "off\n"))
    } else {
        match fs::remove_file(&path) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    };
    match result {
        Ok(()) => {
            if disable {
                println!("decoy off");
            } else {
                println!("decoy on");
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(1)
        }
    }
}

fn command_stdout(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .ok()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default()
}

fn scan_cli(path: &Path) -> ExitCode {
    let home = home_dir();
    let clam = Command::new("clamdscan")
        .args(["--no-summary", "--fdpass"])
        .arg(path)
        .output()
        .ok();
    let clam_text = clam
        .as_ref()
        .map(|out| String::from_utf8_lossy(&out.stdout).to_string());
    match scan_file(&home, path, clam_text.as_deref()) {
        Ok(Verdict::Clean) => {
            mark_untrusted(path);
            println!("clean (untrusted)");
            ExitCode::SUCCESS
        }
        Ok(Verdict::Malicious { signature }) => {
            log_event("malicious", &signature);
            eprintln!("malicious: {signature}");
            ExitCode::from(3)
        }
        Ok(Verdict::Unscanned { reason }) => {
            mark_untrusted(path);
            log_event("unscanned", &reason);
            eprintln!("{reason} (untrusted)");
            ExitCode::from(4)
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(1)
        }
    }
}

fn watch(dir: &Path) -> ExitCode {
    let mut seen = std::collections::BTreeSet::new();
    loop {
        let names = fs::read_dir(dir)
            .map(|entries| {
                entries
                    .filter_map(|entry| entry.ok())
                    .filter(|entry| {
                        entry
                            .file_type()
                            .map(|kind| kind.is_file())
                            .unwrap_or(false)
                    })
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for name in new_download_names(&names, &mut seen) {
            let _ = scan_cli(&dir.join(name));
        }
        thread::sleep(Duration::from_secs(2));
    }
}

fn serve() -> ExitCode {
    let runtime = PathBuf::from("/run/surfos");
    if fs::create_dir_all(&runtime).is_err() {
        eprintln!("could not create /run/surfos");
        return ExitCode::from(1);
    }
    let socket_path = runtime.join("breakwater.sock");
    let _ = fs::remove_file(&socket_path);
    let listener = match UnixListener::bind(&socket_path) {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(1);
        }
    };
    for conn in listener.incoming() {
        let Ok(stream) = conn else { continue };
        let _ = answer(stream);
    }
    ExitCode::SUCCESS
}

fn answer(stream: UnixStream) -> Result<(), ()> {
    let mut reader = BufReader::new(stream.try_clone().map_err(|_| ())?);
    let mut line = String::new();
    reader.read_line(&mut line).map_err(|_| ())?;
    let evidence = live_evidence();
    let events = read_events(&event_log(), 50).unwrap_or_default();
    let response = handle(&line, &evidence, &events);
    if let Response::Denied { ref detail } = response {
        log_event("denied", detail);
    }
    if let Ok(request) = serde_json::from_str::<Request>(line.trim()) {
        match request {
            Request::Radio { enable } => {
                if let Ok(argv) = radio_argv("bluetooth.service", enable) {
                    let _ = Command::new(&argv[0]).args(&argv[1..]).status();
                }
            }
            Request::UsbAllow {
                vendor,
                product,
                serial,
            } => {
                if let Ok(rule) = usb_rule(vendor, product, &serial) {
                    let dir = PathBuf::from("/etc/usbguard/rules.d");
                    let _ = fs::create_dir_all(&dir);
                    let path = dir.join(format!("{vendor:04x}-{product:04x}.conf"));
                    let _ = fs::write(path, format!("{rule}\n"));
                }
            }
            _ => {}
        }
    }
    let text = serde_json::to_string(&response).map_err(|_| ())?;
    let mut writer = stream;
    writer.write_all(text.as_bytes()).map_err(|_| ())?;
    writer.write_all(b"\n").map_err(|_| ())?;
    Ok(())
}

fn live_evidence() -> Evidence {
    let selinux = fs::read_to_string("/sys/fs/selinux/enforce").unwrap_or_default();
    let mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
    let root_opts = mounts
        .lines()
        .find(|line| line.split_whitespace().nth(1) == Some("/"))
        .and_then(|line| line.split_whitespace().nth(3))
        .unwrap_or("");
    let shadow = fs::read_to_string("/etc/shadow").unwrap_or_default();
    let crypttab = fs::read_to_string("/etc/crypttab").unwrap_or_default();
    let nft = fs::read_to_string("/etc/nftables.conf").unwrap_or_default();
    let cmdline = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    let dnf = fs::read_to_string("/etc/dnf/dnf.conf").unwrap_or_default();
    let secure =
        fs::read("/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c").ok();
    let unit = fs::read_to_string("/usr/lib/systemd/user/surfos-aibot.service").unwrap_or_default();
    let aibot_bind = surfos_breakwater::aibot_bind_posture(&unit);
    let browser = browser_state();
    Evidence {
        root_readonly: mount_is_readonly(root_opts),
        ostree_booted: Path::new("/run/ostree-booted").exists() || mounts.contains("composefs"),
        selinux: parse_selinux_enforce(&selinux).to_string(),
        secure_boot: secure.as_deref().and_then(parse_secure_boot_efivar),
        measured_boot: Path::new("/sys/class/tpm/tpm0").exists()
            || Path::new("/dev/tpmrm0").exists(),
        disk_encrypted: crypttab_uses_encryption(&crypttab),
        firewall_drop: surfos_breakwater::nft_input_drops(&nft),
        usbguard: Path::new("/usr/bin/usbguard").exists()
            || Path::new("/run/usbguard.pid").exists(),
        update_timer: Path::new("/usr/lib/systemd/system/surfos-tide.timer").exists(),
        trusted_update_key: trusted_key_present(),
        telemetry_disabled: dnf_countme_disabled(&dnf)
            || Path::new("/usr/share/surfos/telemetry-disabled").exists(),
        root_locked: shadow_root_locked(&shadow),
        lockdown_cmdline: surfos_breakwater::cmdline_has_lockdown(&cmdline),
        scanner_available: Path::new("/usr/bin/clamdscan").exists(),
        developer_mode: Path::new("/usr/lib/surfos/developer-mode").exists(),
        aibot_loopback: aibot_bind.0,
        aibot_exposed: aibot_bind.1,
        aibot_owners: surfos_breakwater::single_aibot_owner(&aibot_owner_names()),
        aibot_clones_loopback: surfos_breakwater::clones_stay_on_loopback(&aibot_clone_hosts()),
        aibot_connector_egress: surfos_breakwater::connector_egress_allowed(&unit),
        browser_policy: browser.policies_locked,
        browser_confined: browser.confined,
        browser_pinned: browser.ublock_pinned,
        browser_ublock: browser.ublock_installed,
        browser_themes: browser.themes_ready,
        browser_engine: browser.engine_present,
        browser_fallback: browser.fallback_present,
    }
}

fn browser_state() -> surfos_browser::BrowserState {
    surfos_browser::state_from_paths(
        Path::new("/usr/share/surfos/browser/source"),
        Path::new(surfos_browser::ENGINE_PATH),
        Path::new("/usr/bin/bwrap"),
        Path::new(surfos_browser::UBLOCK_PATH),
    )
}

fn browser_card() -> surfos_browser::BrowserCard {
    surfos_browser::browser_card(&browser_state())
}

fn mark_untrusted(path: &Path) {
    for argv in untrusted_mark_argv(path) {
        if argv.is_empty() {
            continue;
        }
        let _ = Command::new(&argv[0]).args(&argv[1..]).status();
    }
}

fn aibot_clone_hosts() -> Vec<String> {
    let mut hosts = Vec::new();
    for base in [Path::new("/home"), Path::new("/var/home")] {
        let Ok(entries) = fs::read_dir(base) else {
            continue;
        };
        for entry in entries.filter_map(|item| item.ok()) {
            let root = entry.path().join(".local/share/surfos/aibot");
            let fleet = root.join("fleet");
            if fleet.is_dir() {
                collect_clone_hosts(&fleet, &mut hosts, 0);
            }
            let db = root.join("aibot.db");
            if db.is_file() {
                hosts.extend(listen_hosts_in_db(&db));
            }
        }
    }
    hosts
}

fn collect_clone_hosts(dir: &Path, hosts: &mut Vec<String>, depth: u32) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(|item| item.ok()) {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            collect_clone_hosts(&path, hosts, depth + 1);
            continue;
        }
        if !kind.is_file() || path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        if fs::metadata(&path)
            .map(|meta| meta.len() > 1_048_576)
            .unwrap_or(true)
        {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&path) {
            hosts.extend(surfos_breakwater::clone_listen_hosts(&text));
        }
    }
}

fn listen_hosts_in_db(path: &Path) -> Vec<String> {
    let script = "\
import sqlite3, sys\n\
try:\n\
    conn = sqlite3.connect('file:' + sys.argv[1] + '?mode=ro', uri=True)\n\
    rows = conn.execute('select listen_host from fleet_instances')\n\
except Exception:\n\
    raise SystemExit(0)\n\
for row in rows:\n\
    if row[0]:\n\
        print(row[0])\n";
    let Ok(output) = Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(path)
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
        .collect()
}

fn aibot_owner_names() -> Vec<String> {
    let mut names = Vec::new();
    for base in [Path::new("/home"), Path::new("/var/home")] {
        let Ok(entries) = fs::read_dir(base) else {
            continue;
        };
        for entry in entries.filter_map(|item| item.ok()) {
            let marker = entry.path().join(".local/share/surfos/aibot/ENROLLED");
            if marker.is_file() {
                if let Ok(name) = entry.file_name().into_string() {
                    names.push(name);
                }
            }
        }
    }
    names
}

fn trusted_key_present() -> bool {
    let dir = Path::new("/usr/share/surfos/keys");
    fs::read_dir(dir)
        .map(|entries| {
            entries.filter_map(|e| e.ok()).any(|e| {
                e.path()
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext == "pub")
            })
        })
        .unwrap_or(false)
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn event_log() -> PathBuf {
    PathBuf::from("/var/lib/surfos/breakwater/events.jsonl")
}

fn log_event(kind: &str, detail: &str) {
    let event = Event {
        time_unix: now_unix(),
        kind: kind.to_string(),
        detail: detail.to_string(),
    };
    if append_event(&event_log(), &event).is_err() {
        let fallback = home_dir().join(".local/state/surfos/events.jsonl");
        let _ = append_event(&fallback, &event);
    }
}
