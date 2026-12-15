// SPDX-License-Identifier: Apache-2.0
//! Breakwater reports whether the locked protections are in force, scans
//! downloads, and quarantines files the scanner calls malicious.
//!
//! There is no request that turns a protection off or clears the event log.

#![forbid(unsafe_code)]

pub mod contain;
pub mod firmware;
pub mod hardware;
pub mod report;

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use surfos_common::confine::{self, ConfineError};
use surfos_common::sanitize_filename;
use thiserror::Error;

const EICAR_PREFIX: &[u8] = b"X5O!P%@AP[4\\PZX54(P^)7CC)7}$EICAR";
const RADIO_UNIT: &str = "bluetooth.service";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum BreakError {
    #[error("request is not allowed")]
    Denied,
    #[error("path is outside the allowed directory")]
    Path,
    #[error("scanner result could not be read")]
    Scanner,
    #[error("io error")]
    Io,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    pub root_readonly: bool,
    pub ostree_booted: bool,
    pub selinux: String,
    pub secure_boot: Option<bool>,
    pub measured_boot: bool,
    pub disk_encrypted: bool,
    pub firewall_drop: bool,
    pub usbguard: bool,
    pub update_timer: bool,
    pub trusted_update_key: bool,
    pub telemetry_disabled: bool,
    pub root_locked: bool,
    pub lockdown_cmdline: bool,
    pub scanner_available: bool,
    pub developer_mode: bool,
    pub aibot_loopback: bool,
    pub aibot_exposed: bool,
    pub aibot_owners: u32,
    pub aibot_clones_loopback: bool,
    pub aibot_connector_egress: bool,
    pub browser_policy: bool,
    pub browser_confined: bool,
    pub browser_pinned: bool,
    pub browser_ublock: bool,
    pub browser_themes: bool,
    pub browser_engine: bool,
    pub browser_fallback: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub ok: bool,
    pub locked: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Posture {
    pub healthy: bool,
    pub checks: Vec<Check>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub time_unix: u64,
    pub kind: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum Verdict {
    Clean,
    Malicious { signature: String },
    Unscanned { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Posture,
    Scan {
        path: String,
    },
    Quarantine {
        path: String,
    },
    Events {
        limit: Option<usize>,
    },
    UsbAllow {
        vendor: u16,
        product: u16,
        serial: String,
    },
    Radio {
        enable: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    Posture { posture: Posture },
    Verdict { verdict: Verdict },
    Quarantined { path: String },
    Events { events: Vec<Event> },
    UsbRule { rule: String },
    Radio { argv: Vec<String> },
    Denied { detail: String },
}

pub fn evaluate(evidence: &Evidence) -> Posture {
    let checks = vec![
        check(
            "immutable_root",
            evidence.root_readonly && evidence.ostree_booted,
            "read-only image root",
        ),
        check(
            "selinux",
            evidence.selinux == "enforcing",
            format!("selinux {}", evidence.selinux),
        ),
        check(
            "secure_boot",
            evidence.secure_boot == Some(true),
            match evidence.secure_boot {
                Some(true) => "secure boot on",
                Some(false) => "secure boot off",
                None => "secure boot unknown",
            },
        ),
        check("measured_boot", evidence.measured_boot, "measured boot"),
        check(
            "disk_encryption",
            evidence.disk_encrypted,
            "disk encryption",
        ),
        check("firewall", evidence.firewall_drop, "inbound default deny"),
        check("usbguard", evidence.usbguard, "usb device policy"),
        check(
            "automatic_updates",
            evidence.update_timer && evidence.trusted_update_key,
            "signed update timer and trusted key",
        ),
        check(
            "telemetry",
            evidence.telemetry_disabled,
            "telemetry disabled",
        ),
        check("root_login", evidence.root_locked, "root account locked"),
        check("lockdown", evidence.lockdown_cmdline, "kernel lockdown"),
        check("scanner", evidence.scanner_available, "malware scanner"),
        check(
            "browser",
            evidence.browser_policy
                && evidence.browser_confined
                && evidence.browser_pinned
                && evidence.browser_ublock
                && evidence.browser_themes
                && (evidence.browser_engine || evidence.browser_fallback),
            format!(
                "policy={} confined={} pin={} blocker={} themes={} engine={} fallback={}",
                evidence.browser_policy,
                evidence.browser_confined,
                evidence.browser_pinned,
                evidence.browser_ublock,
                evidence.browser_themes,
                evidence.browser_engine,
                evidence.browser_fallback
            ),
        ),
        check(
            "aibot",
            evidence.aibot_loopback
                && !evidence.aibot_exposed
                && evidence.aibot_owners == 1
                && evidence.aibot_clones_loopback
                && evidence.aibot_connector_egress,
            format!(
                "loopback={} exposed={} owners={} clones_loopback={} connector_egress={}",
                evidence.aibot_loopback,
                evidence.aibot_exposed,
                evidence.aibot_owners,
                evidence.aibot_clones_loopback,
                evidence.aibot_connector_egress
            ),
        ),
        Check {
            id: "developer_image",
            ok: true,
            locked: true,
            detail: if evidence.developer_mode {
                "developer image marker present; protections stay on".into()
            } else {
                "production image".into()
            },
        },
    ];
    let healthy = checks
        .iter()
        .filter(|item| item.id != "developer_image")
        .all(|item| item.ok);
    Posture { healthy, checks }
}

fn check(id: &'static str, ok: bool, detail: impl Into<String>) -> Check {
    Check {
        id,
        ok,
        locked: true,
        detail: detail.into(),
    }
}

pub fn parse_selinux_enforce(text: &str) -> &'static str {
    match text.trim() {
        "1" => "enforcing",
        "0" => "permissive",
        _ => "unknown",
    }
}

pub fn mount_is_readonly(options: &str) -> bool {
    options.split(',').any(|part| part == "ro")
}

pub fn parse_secure_boot_efivar(bytes: &[u8]) -> Option<bool> {
    if bytes.len() < 5 {
        return None;
    }
    Some(bytes[4] == 1)
}

pub fn crypttab_uses_encryption(text: &str) -> bool {
    text.lines().any(|line| {
        let trimmed = line.trim();
        !trimmed.is_empty() && !trimmed.starts_with('#')
    })
}

pub fn shadow_root_locked(text: &str) -> bool {
    text.lines().any(|line| {
        let Some(rest) = line.strip_prefix("root:") else {
            return false;
        };
        let field = rest.split(':').next().unwrap_or("");
        field.is_empty() || field.starts_with('!') || field.starts_with('*')
    })
}

pub fn nft_input_drops(text: &str) -> bool {
    text.lines().any(|line| {
        let compact = line.split_whitespace().collect::<Vec<_>>().join(" ");
        compact.contains("hook input") && compact.contains("policy drop")
            || compact == "policy drop;"
    }) || text.contains("policy drop")
}

pub fn cmdline_has_lockdown(text: &str) -> bool {
    text.split_whitespace()
        .any(|arg| arg == "lockdown=confidentiality" || arg.starts_with("lockdown=confidentiality"))
}

pub fn dnf_countme_disabled(text: &str) -> bool {
    text.lines().any(|line| {
        let compact = line.split_whitespace().collect::<String>();
        compact == "countme=false" || compact == "countme=0"
    })
}

pub fn inspect_prefix(bytes: &[u8]) -> Verdict {
    if bytes
        .windows(EICAR_PREFIX.len())
        .any(|window| window == EICAR_PREFIX)
    {
        Verdict::Malicious {
            signature: "EICAR-test".into(),
        }
    } else {
        Verdict::Clean
    }
}

pub fn parse_clam_output(text: &str) -> Verdict {
    if let Some(line) = text.lines().find(|line| line.contains("FOUND")) {
        let signature = line
            .rsplit(':')
            .next()
            .unwrap_or("unknown")
            .trim()
            .trim_end_matches("FOUND")
            .trim()
            .to_string();
        Verdict::Malicious {
            signature: if signature.is_empty() {
                "unknown".into()
            } else {
                signature
            },
        }
    } else if text.lines().any(|line| line.trim_end().ends_with("OK")) {
        Verdict::Clean
    } else {
        Verdict::Unscanned {
            reason: "scanner output was not a clean or malicious result".into(),
        }
    }
}

pub fn usb_rule(vendor: u16, product: u16, serial: &str) -> Result<String, BreakError> {
    if vendor == 0 || product == 0 {
        return Err(BreakError::Denied);
    }
    if serial
        .chars()
        .any(|ch| !(ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '_'))
        || serial.len() > 64
        || serial.contains('\n')
    {
        return Err(BreakError::Denied);
    }
    if serial.is_empty() {
        Ok(format!("allow id {vendor:04x}:{product:04x}"))
    } else {
        Ok(format!(
            "allow id {vendor:04x}:{product:04x} serial \"{serial}\""
        ))
    }
}

pub fn radio_argv(unit: &str, enable: bool) -> Result<Vec<String>, BreakError> {
    if unit != RADIO_UNIT {
        return Err(BreakError::Denied);
    }
    let action = if enable { "start" } else { "stop" };
    Ok(vec!["systemctl".into(), action.into(), RADIO_UNIT.into()])
}

pub fn handle(request_line: &str, evidence: &Evidence, events: &[Event]) -> Response {
    let parsed = serde_json::from_str::<Request>(request_line);
    let Ok(request) = parsed else {
        return Response::Denied {
            detail: "unknown request".into(),
        };
    };
    match request {
        Request::Posture => Response::Posture {
            posture: evaluate(evidence),
        },
        Request::Events { limit } => {
            let limit = limit.unwrap_or(50).min(200);
            let start = events.len().saturating_sub(limit);
            Response::Events {
                events: events[start..].to_vec(),
            }
        }
        Request::UsbAllow {
            vendor,
            product,
            serial,
        } => match usb_rule(vendor, product, &serial) {
            Ok(rule) => Response::UsbRule { rule },
            Err(_) => Response::Denied {
                detail: "usb rule is too broad".into(),
            },
        },
        Request::Radio { enable } => match radio_argv(RADIO_UNIT, enable) {
            Ok(argv) => Response::Radio { argv },
            Err(_) => Response::Denied {
                detail: "radio unit is not allowed".into(),
            },
        },
        Request::Scan { .. } | Request::Quarantine { .. } => Response::Denied {
            detail: "path requests are handled by the filesystem API".into(),
        },
    }
}

pub fn scan_file(
    root: &Path,
    requested: &Path,
    clam_output: Option<&str>,
) -> Result<Verdict, BreakError> {
    let path = confine::confine(root, requested).map_err(map_confine)?;
    let meta = fs::symlink_metadata(&path).map_err(|_| BreakError::Path)?;
    if !meta.is_file() {
        return Err(BreakError::Path);
    }
    let mut file = File::open(&path).map_err(|_| BreakError::Io)?;
    let mut prefix = vec![0; 4096];
    let read = file.read(&mut prefix).map_err(|_| BreakError::Io)?;
    prefix.truncate(read);
    let local = inspect_prefix(&prefix);
    if matches!(local, Verdict::Malicious { .. }) {
        return Ok(local);
    }
    match clam_output {
        Some(text) => Ok(parse_clam_output(text)),
        None => Ok(Verdict::Unscanned {
            reason: "scanner is not running".into(),
        }),
    }
}

pub fn quarantine_file(
    root: &Path,
    quarantine: &Path,
    requested: &Path,
) -> Result<PathBuf, BreakError> {
    fs::create_dir_all(quarantine).map_err(|_| BreakError::Io)?;
    let source = confine::confine(root, requested).map_err(map_confine)?;
    let dest_root = confine::confine(root, quarantine).map_err(map_confine)?;
    let name = sanitize_filename(
        source
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file"),
    );
    let dest = dest_root.join(format!(
        "{}-{name}",
        surfos_common::sha256_hex(name.as_bytes())
    ));
    fs::rename(&source, &dest).map_err(|_| BreakError::Io)?;
    Ok(dest)
}

fn map_confine(err: ConfineError) -> BreakError {
    match err {
        ConfineError::Escape | ConfineError::Symlink | ConfineError::Root => BreakError::Path,
        ConfineError::Io => BreakError::Io,
    }
}

pub fn append_event(path: &Path, event: &Event) -> Result<(), BreakError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| BreakError::Io)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|_| BreakError::Io)?;
    let line = serde_json::to_string(event).map_err(|_| BreakError::Io)?;
    if line.contains('\n') {
        return Err(BreakError::Denied);
    }
    file.write_all(line.as_bytes())
        .map_err(|_| BreakError::Io)?;
    file.write_all(b"\n").map_err(|_| BreakError::Io)?;
    Ok(())
}

pub fn read_events(path: &Path, limit: usize) -> Result<Vec<Event>, BreakError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(BreakError::Io),
    };
    let mut events = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        events.push(serde_json::from_str(line).map_err(|_| BreakError::Io)?);
    }
    let start = events.len().saturating_sub(limit);
    Ok(events[start..].to_vec())
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn new_download_names(names: &[String], seen: &mut BTreeSet<String>) -> Vec<String> {
    let mut fresh = Vec::new();
    for name in names {
        if name.ends_with(".part") || name.ends_with(".crdownload") || name.ends_with(".tmp") {
            continue;
        }
        if seen.insert(name.clone()) {
            fresh.push(name.clone());
        }
    }
    fresh
}

/// The unit must listen on loopback and keep exposure off.
/// `IPAddressAllow=0.0.0.0/0` is the outbound connector exception. It is not a listen address.
pub fn aibot_bind_posture(unit: &str) -> (bool, bool) {
    let lower = unit.to_ascii_lowercase();
    let exposed = lower.contains("aibot_host=0.0.0.0")
        || lower.contains("--host 0.0.0.0")
        || lower.contains("--host=0.0.0.0")
        || lower.contains("aibot_expose=1");
    let loopback = lower.contains("aibot_host=127.0.0.1")
        && lower.contains("--host 127.0.0.1")
        && lower.contains("aibot_expose=0")
        && lower.contains("ipaddressdeny=any")
        && lower.contains("ipaddressallow=localhost")
        && lower.contains("aibot/fleet")
        && !exposed;
    (loopback, exposed)
}

/// Connectors may open outbound HTTPS. The dashboard listen address stays on loopback.
pub fn connector_egress_allowed(unit: &str) -> bool {
    let lower = unit.to_ascii_lowercase();
    lower.contains("ipaddressdeny=any")
        && lower.contains("ipaddressallow=localhost")
        && lower.contains("ipaddressallow=0.0.0.0/0")
        && lower.contains("ipaddressallow=::/0")
        && lower.contains("--host 127.0.0.1")
        && !lower.contains("aibot_expose=1")
        && !lower.contains("aibot_host=0.0.0.0")
}

pub fn is_loopback_host(host: &str) -> bool {
    matches!(
        host.trim().trim_matches('"').to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "::1"
    )
}

/// Pull `listen_host` values out of fleet records. An empty list is fine.
pub fn clone_listen_hosts(text: &str) -> Vec<String> {
    let mut hosts = Vec::new();
    let mut rest = text;
    while let Some(index) = rest.find("listen_host") {
        let after = &rest[index + "listen_host".len()..];
        rest = after;
        let Some(colon) = after.find(':') else {
            continue;
        };
        let Some(quote) = after[colon..].find('"') else {
            continue;
        };
        let value_at = colon + quote + 1;
        let Some(end) = after[value_at..].find('"') else {
            continue;
        };
        hosts.push(after[value_at..value_at + end].to_string());
    }
    hosts
}

pub fn clones_stay_on_loopback(hosts: &[String]) -> bool {
    hosts.iter().all(|host| is_loopback_host(host))
}

/// Exactly one enrolled owner is acceptable. Zero means setup is unfinished.
pub fn single_aibot_owner(names: &[String]) -> u32 {
    let mut unique = std::collections::BTreeSet::new();
    for name in names {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            unique.insert(trimmed.to_string());
        }
    }
    u32::try_from(unique.len()).unwrap_or(u32::MAX)
}

/// Mark a finished download untrusted. A clean scan does not make it trusted.
pub fn untrusted_mark_argv(path: &Path) -> Vec<Vec<String>> {
    let file = path.display().to_string();
    vec![
        vec![
            "setfattr".into(),
            "-n".into(),
            "user.surfos.untrusted".into(),
            "-v".into(),
            "1".into(),
            file.clone(),
        ],
        vec![
            "setfattr".into(),
            "-n".into(),
            "user.xdg.origin.url".into(),
            "-v".into(),
            "untrusted-download".into(),
            file,
        ],
    ]
}

pub fn clam_argv(path: &Path) -> Vec<String> {
    vec![
        "clamdscan".into(),
        "--no-summary".into(),
        "--fdpass".into(),
        path.display().to_string(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy() -> Evidence {
        Evidence {
            root_readonly: true,
            ostree_booted: true,
            selinux: "enforcing".into(),
            secure_boot: Some(true),
            measured_boot: true,
            disk_encrypted: true,
            firewall_drop: true,
            usbguard: true,
            update_timer: true,
            trusted_update_key: true,
            telemetry_disabled: true,
            root_locked: true,
            lockdown_cmdline: true,
            scanner_available: true,
            developer_mode: false,
            aibot_loopback: true,
            aibot_exposed: false,
            aibot_owners: 1,
            aibot_clones_loopback: true,
            aibot_connector_egress: true,
            browser_policy: true,
            browser_confined: true,
            browser_pinned: true,
            browser_ublock: true,
            browser_themes: true,
            browser_engine: false,
            browser_fallback: true,
        }
    }

    #[test]
    fn aibot_must_stay_on_loopback_with_one_owner() {
        let unit = "\
ExecStart=/usr/bin/aibot serve --host 127.0.0.1 --port 8080\n\
Environment=AIBOT_HOST=127.0.0.1\n\
Environment=AIBOT_EXPOSE=0\n\
ReadWritePaths=%h/.local/share/surfos/aibot/fleet\n\
IPAddressDeny=any\n\
IPAddressAllow=localhost\n\
IPAddressAllow=0.0.0.0/0\n\
IPAddressAllow=::/0\n";
        let (loopback, exposed) = aibot_bind_posture(unit);
        assert!(loopback);
        assert!(!exposed);
        assert!(connector_egress_allowed(unit));
        let hosts = clone_listen_hosts(r#""listen_host": "127.0.0.1""#);
        assert_eq!(hosts, vec!["127.0.0.1".to_string()]);
        assert!(clones_stay_on_loopback(&hosts));
        assert!(!clones_stay_on_loopback(&["10.1.1.1".into()]));
        let (bad_loop, bad_exposed) =
            aibot_bind_posture("Environment=AIBOT_HOST=0.0.0.0\nEnvironment=AIBOT_EXPOSE=1\n");
        assert!(!bad_loop);
        assert!(bad_exposed);
        let sneaky = unit
            .replace("--host 127.0.0.1", "--host 0.0.0.0")
            .replace("AIBOT_HOST=127.0.0.1", "AIBOT_HOST=0.0.0.0");
        let (sneaky_loop, sneaky_exposed) = aibot_bind_posture(&sneaky);
        assert!(!sneaky_loop);
        assert!(sneaky_exposed);
        assert!(!connector_egress_allowed(&sneaky));
        assert_eq!(single_aibot_owner(&["surfer".into()]), 1);
        assert_eq!(single_aibot_owner(&[]), 0);
        assert_eq!(single_aibot_owner(&["surfer".into(), "guest".into()]), 2);
        let mut weak = healthy();
        weak.aibot_owners = 2;
        assert!(!evaluate(&weak).healthy);
        weak.aibot_owners = 1;
        weak.aibot_exposed = true;
        assert!(!evaluate(&weak).healthy);
        weak.aibot_exposed = false;
        weak.aibot_clones_loopback = false;
        assert!(!evaluate(&weak).healthy);
    }

    #[test]
    fn posture_fails_closed_when_a_lock_is_missing() {
        let ok = evaluate(&healthy());
        assert!(ok.healthy);
        let mut weak = healthy();
        weak.selinux = "permissive".into();
        weak.firewall_drop = false;
        let bad = evaluate(&weak);
        assert!(!bad.healthy);
        assert!(bad
            .checks
            .iter()
            .any(|c| c.id == "selinux" && !c.ok && c.locked));
    }

    #[test]
    fn developer_marker_does_not_waive_checks() {
        let mut evidence = healthy();
        evidence.developer_mode = true;
        evidence.secure_boot = Some(false);
        let posture = evaluate(&evidence);
        assert!(!posture.healthy);
    }

    #[test]
    fn parsers() {
        assert_eq!(parse_selinux_enforce("1\n"), "enforcing");
        assert!(mount_is_readonly("ro,relatime"));
        assert!(!mount_is_readonly("rw,relatime"));
        assert_eq!(parse_secure_boot_efivar(&[0, 0, 0, 0, 1]), Some(true));
        assert!(shadow_root_locked("root:!:1::::::\n"));
        assert!(!shadow_root_locked("root:$6$hash:1::::::\n"));
        assert!(nft_input_drops(
            "type filter hook input priority 0; policy drop;"
        ));
        assert!(cmdline_has_lockdown(
            "quiet lockdown=confidentiality selinux=1"
        ));
        assert!(dnf_countme_disabled("countme = false"));
    }

    #[test]
    fn eicar_and_clam_parser() {
        let sample = b"prefix X5O!P%@AP[4\\PZX54(P^)7CC)7}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!";
        assert!(matches!(inspect_prefix(sample), Verdict::Malicious { .. }));
        assert!(matches!(inspect_prefix(b"hello"), Verdict::Clean));
        assert!(matches!(
            parse_clam_output("/tmp/a: Eicar-Test FOUND\n"),
            Verdict::Malicious { .. }
        ));
        assert_eq!(parse_clam_output("/tmp/a: OK\n"), Verdict::Clean);
    }

    #[test]
    fn usb_and_radio_allowlists() {
        assert!(usb_rule(0, 0, "").is_err());
        let rule = usb_rule(0x1234, 0x5678, "ABC_1").unwrap();
        assert_eq!(rule, "allow id 1234:5678 serial \"ABC_1\"");
        assert!(radio_argv("bluetooth.service", true).is_ok());
        assert!(radio_argv("nftables.service", false).is_err());
        assert!(radio_argv("sshd.service", true).is_err());
        assert!(radio_argv("firewalld.service", false).is_err());
    }

    #[test]
    fn unknown_opcode_is_denied_and_log_is_append_only() {
        let evidence = healthy();
        let response = handle(
            "{\"op\":\"setenforce\",\"mode\":\"permissive\"}",
            &evidence,
            &[],
        );
        assert!(matches!(response, Response::Denied { .. }));
        let response = handle("{\"op\":\"clear_log\"}", &evidence, &[]);
        assert!(matches!(response, Response::Denied { .. }));
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("events.jsonl");
        append_event(
            &log,
            &Event {
                time_unix: 1,
                kind: "denied".into(),
                detail: "setenforce".into(),
            },
        )
        .unwrap();
        append_event(
            &log,
            &Event {
                time_unix: 2,
                kind: "scan".into(),
                detail: "clean".into(),
            },
        )
        .unwrap();
        let events = read_events(&log, 10).unwrap();
        assert_eq!(events.len(), 2);
        assert!(fs::read_to_string(&log).unwrap().lines().count() == 2);
    }

    #[test]
    fn scan_rejects_escape_and_quarantines_inside_home() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        fs::create_dir_all(home.join("Downloads")).unwrap();
        fs::write(home.join("Downloads/note.txt"), b"hello").unwrap();
        let verdict = scan_file(
            &home,
            Path::new("Downloads/note.txt"),
            Some("note.txt: OK\n"),
        )
        .unwrap();
        assert_eq!(verdict, Verdict::Clean);
        assert!(scan_file(&home, Path::new("../outside"), None).is_err());
        let q = home.join(".local/share/surfos/quarantine");
        fs::write(home.join("Downloads/bad.bin"), EICAR_PREFIX).unwrap();
        let dest = quarantine_file(&home, &q, Path::new("Downloads/bad.bin")).unwrap();
        assert!(dest.starts_with(home.canonicalize().unwrap()));
        assert!(!home.join("Downloads/bad.bin").exists());
    }

    #[test]
    fn download_watcher_skips_partials() {
        let mut seen = BTreeSet::new();
        let fresh = new_download_names(
            &[
                "report.docx".into(),
                "report.docx.part".into(),
                "page.crdownload".into(),
            ],
            &mut seen,
        );
        assert_eq!(fresh, vec!["report.docx".to_string()]);
        assert!(new_download_names(&["report.docx".into()], &mut seen).is_empty());
    }

    #[test]
    fn downloads_are_marked_untrusted_and_browser_policy_is_required() {
        let argv = untrusted_mark_argv(Path::new("/home/surfer/Downloads/report.bin"));
        assert!(argv.iter().any(|cmd| {
            cmd.windows(4).any(|item| {
                item[0] == "-n"
                    && item[1] == "user.surfos.untrusted"
                    && item[2] == "-v"
                    && item[3] == "1"
            })
        }));
        let mut evidence = healthy();
        assert!(evaluate(&evidence).healthy);
        evidence.browser_policy = false;
        assert!(!evaluate(&evidence).healthy);
        evidence.browser_policy = true;
        evidence.browser_engine = false;
        assert!(evaluate(&evidence).healthy);
    }
}
