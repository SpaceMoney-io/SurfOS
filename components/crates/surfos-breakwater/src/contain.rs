// SPDX-License-Identifier: Apache-2.0
//! Device containment and a management-port decoy.
//!
//! The decoy accepts a connection, hashes the bytes it was sent, waits, and
//! answers with a fixed banner. It does not parse those bytes into actions,
//! does not echo them, and does not open a connection of its own.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use surfos_common::sha256_hex;
use thiserror::Error;

pub const HONEST_LIMIT: &str = "\
A backdoor running inside the CPU management engine operates below the \
operating system and cannot be sandboxed by software. SurfOS isolates \
devices, cuts the management engine network path where that is possible, \
and traps remote attempts.";

pub const DECOY_TCP_PORTS: &[u16] = &[16992, 16993, 16994, 16995, 623, 664, 5900];
pub const DECOY_UDP_PORTS: &[u16] = &[623];
pub const CHAIN_GENESIS: &str = "surfos-decoy-chain-v1";
pub const DISABLE_PHRASE: &str = "DISABLE";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ContainError {
    #[error("type DISABLE to confirm turning remote management off")]
    ConfirmationRequired,
    #[error("remote management was not detected")]
    NothingToDisable,
    #[error("refusing to disable the only network port")]
    OnlyNic,
    #[error("the decoy record was rejected")]
    Rejected,
    #[error("the decoy log does not chain")]
    Chain,
    #[error("io error")]
    Io,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContainedDevice {
    pub kind: String,
    pub name: String,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContainmentReport {
    pub honest_limit: &'static str,
    pub iommu_strict: bool,
    pub usb_default_deny: bool,
    pub thunderbolt_default_deny: bool,
    pub devices: Vec<ContainedDevice>,
    pub amt: bool,
    pub vpro: bool,
    pub ism: bool,
    pub dash: bool,
    pub shared_nic: bool,
    pub other_nic: bool,
    pub recommendation: String,
    pub decoy_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub cmdline: String,
    pub usbguard_rules: String,
    pub bolt_config: String,
    pub pci: String,
    pub iommu_groups: Vec<(String, String)>,
    pub usb_devices: Vec<String>,
    pub decoy_disabled: bool,
}

pub fn iommu_strict(cmdline: &str) -> bool {
    let args: Vec<&str> = cmdline.split_whitespace().collect();
    let has = |needle: &str| args.contains(&needle);
    has("intel_iommu=on")
        && has("amd_iommu=force_isolation")
        && has("iommu.strict=1")
        && has("iommu=force")
        && has("efi=disable_early_pci_dma")
        && has("nosmt")
}

pub fn usb_default_deny(rules: &str) -> bool {
    let mut allow_all = false;
    let mut blocked = false;
    for line in rules.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed == "allow" || trimmed.starts_with("allow id *") {
            allow_all = true;
        }
        if trimmed == "block" {
            blocked = true;
        }
    }
    blocked && !allow_all
}

pub fn thunderbolt_default_deny(config: &str) -> bool {
    config.lines().any(|line| {
        let compact = line.split_whitespace().collect::<String>();
        compact.eq_ignore_ascii_case("AuthMode=disabled")
    })
}

pub fn management_flags(pci: &str) -> (bool, bool, bool, bool, bool, bool) {
    let mut amt = false;
    let mut vpro = false;
    let mut ism = false;
    let mut dash = false;
    let mut shared = false;
    let mut other = false;
    for line in pci.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("active management") || lower.contains("amt]") || lower.contains(" amt") {
            amt = true;
        }
        if lower.contains("vpro") {
            vpro = true;
        }
        if lower.contains("standard manageability") || lower.contains(" ism") {
            ism = true;
        }
        if lower.contains("dash") {
            dash = true;
        }
        if lower.contains("ethernet") || lower.contains("network controller") {
            if lower.contains("i217") || lower.contains("i218") || lower.contains("i219") {
                shared = true;
            } else {
                other = true;
            }
        }
        if lower.contains("management engine") || lower.contains(" mei") {
            amt = amt || lower.contains("amt");
        }
    }
    (amt, vpro, ism, dash, shared, other)
}

pub fn recommendation(shared_nic: bool, other_nic: bool, management: bool) -> String {
    if !management && !shared_nic {
        return "No management-engine network service was detected from the operating system. That does not prove the management engine is absent.".into();
    }
    if shared_nic && other_nic {
        "The onboard network port can carry management-engine traffic the operating system does not see. A USB or PCIe network adapter is present. You can disable the onboard port after typing DISABLE. SurfOS will not disable it until then.".into()
    } else if shared_nic {
        "The onboard network port can carry management-engine traffic the operating system does not see. Add a USB or PCIe network adapter before disabling that port. SurfOS will not disable the only network port.".into()
    } else {
        "Remote management was reported. Unprovision it after typing DISABLE. SurfOS cannot sandbox a management engine that stays inside the processor.".into()
    }
}

pub fn decoy_enabled(disabled_marker: bool) -> bool {
    !disabled_marker
}

pub fn report_from(snapshot: &Snapshot) -> ContainmentReport {
    let (amt, vpro, ism, dash, shared, other) = management_flags(&snapshot.pci);
    let management = amt || vpro || ism || dash;
    let mut devices = Vec::new();
    for (group, name) in &snapshot.iommu_groups {
        devices.push(ContainedDevice {
            kind: "iommu".into(),
            name: name.clone(),
            state: format!("group {group}"),
        });
    }
    for device in &snapshot.usb_devices {
        let state = if device.to_ascii_lowercase().contains("block") {
            "waiting for the owner"
        } else if device.to_ascii_lowercase().contains("allow") {
            "allowed"
        } else {
            "unknown"
        };
        devices.push(ContainedDevice {
            kind: "usb".into(),
            name: device.clone(),
            state: state.into(),
        });
    }
    ContainmentReport {
        honest_limit: HONEST_LIMIT,
        iommu_strict: iommu_strict(&snapshot.cmdline),
        usb_default_deny: usb_default_deny(&snapshot.usbguard_rules),
        thunderbolt_default_deny: thunderbolt_default_deny(&snapshot.bolt_config),
        devices,
        amt,
        vpro,
        ism,
        dash,
        shared_nic: shared,
        other_nic: other,
        recommendation: recommendation(shared, other, management),
        decoy_enabled: decoy_enabled(snapshot.decoy_disabled),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnprovisionAuth {
    disable_shared_nic: bool,
}

pub fn authorize_unprovision(
    detected: bool,
    phrase: &str,
    shared_nic: bool,
    other_nic: bool,
) -> Result<UnprovisionAuth, ContainError> {
    if !detected {
        return Err(ContainError::NothingToDisable);
    }
    if phrase.trim() != DISABLE_PHRASE {
        return Err(ContainError::ConfirmationRequired);
    }
    if shared_nic && !other_nic {
        return Err(ContainError::OnlyNic);
    }
    Ok(UnprovisionAuth {
        disable_shared_nic: shared_nic && other_nic,
    })
}

pub fn unprovision_argv(auth: &UnprovisionAuth) -> Vec<Vec<String>> {
    let mut commands = vec![vec!["meshcmd".into(), "AmtUnprovision".into()]];
    if auth.disable_shared_nic {
        commands.push(vec![
            "nmcli".into(),
            "device".into(),
            "disconnect".into(),
            "onboard".into(),
        ]);
    }
    commands
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainInput {
    pub time_unix: u64,
    pub source: String,
    pub port: u16,
    pub proto: String,
    pub payload_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainRecord {
    pub time_unix: u64,
    pub source: String,
    pub port: u16,
    pub proto: String,
    pub payload_sha256: String,
    pub prev: String,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecoyHandling {
    pub input: ChainInput,
    pub banner: Vec<u8>,
    pub delay_ms: u64,
}

pub fn tarpit_delay_ms(nbytes: usize) -> u64 {
    1_500 + (nbytes as u64).saturating_mul(2).min(6_500)
}

pub fn banner(port: u16) -> &'static [u8] {
    match port {
        16992..=16995 => {
            b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        }
        5900 => b"RFB 003.003\n",
        623 | 664 => b"\x06\x00\xff\x06",
        _ => b"",
    }
}

pub fn handle_attempt(
    peer: &str,
    port: u16,
    proto: &str,
    payload: &[u8],
    now: u64,
) -> DecoyHandling {
    let banner = banner(port).to_vec();
    DecoyHandling {
        input: ChainInput {
            time_unix: now,
            source: peer.to_string(),
            port,
            proto: proto.to_string(),
            payload_sha256: sha256_hex(payload),
        },
        banner,
        delay_ms: tarpit_delay_ms(payload.len()),
    }
}

pub fn chain_link(prev: &str, input: &ChainInput) -> String {
    sha256_hex(
        format!(
            "{prev}\n{}\n{}\n{}\n{}\n{}",
            input.time_unix, input.source, input.port, input.proto, input.payload_sha256
        )
        .as_bytes(),
    )
}

#[derive(Debug, Default, Clone)]
pub struct Chain {
    pub records: Vec<ChainRecord>,
}

impl Chain {
    pub fn append(&mut self, input: ChainInput) -> ChainRecord {
        let prev = self
            .records
            .last()
            .map(|record| record.hash.clone())
            .unwrap_or_else(|| CHAIN_GENESIS.to_string());
        let hash = chain_link(&prev, &input);
        let record = ChainRecord {
            time_unix: input.time_unix,
            source: input.source,
            port: input.port,
            proto: input.proto,
            payload_sha256: input.payload_sha256,
            prev,
            hash,
        };
        self.records.push(record.clone());
        record
    }

    pub fn verify(&self) -> Result<(), ContainError> {
        let mut prev = CHAIN_GENESIS.to_string();
        for record in &self.records {
            if record.prev != prev {
                return Err(ContainError::Chain);
            }
            let input = ChainInput {
                time_unix: record.time_unix,
                source: record.source.clone(),
                port: record.port,
                proto: record.proto.clone(),
                payload_sha256: record.payload_sha256.clone(),
            };
            if chain_link(&prev, &input) != record.hash {
                return Err(ContainError::Chain);
            }
            prev = record.hash.clone();
        }
        Ok(())
    }
}

pub fn commit_line(chain: &mut Chain, line: &str) -> Result<ChainRecord, ContainError> {
    let value: serde_json::Value =
        serde_json::from_str(line).map_err(|_| ContainError::Rejected)?;
    if value.get("payload").is_some() || value.get("body").is_some() || value.get("data").is_some()
    {
        return Err(ContainError::Rejected);
    }
    let input: ChainInput = serde_json::from_value(value).map_err(|_| ContainError::Rejected)?;
    if input.source.is_empty() || input.payload_sha256.len() != 64 {
        return Err(ContainError::Rejected);
    }
    Ok(chain.append(input))
}

pub fn serve_socket(
    mut stream: TcpStream,
    peer: &str,
    port: u16,
    delay_override: Option<u64>,
) -> Result<ChainInput, ContainError> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut payload = Vec::new();
    let mut buf = [0u8; 512];
    while payload.len() < 2048 {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(read) => payload.extend_from_slice(&buf[..read]),
        }
    }
    let handling = handle_attempt(peer, port, "tcp", &payload, 0);
    let delay_ms = delay_override.unwrap_or(handling.delay_ms);
    if delay_ms > 0 {
        std::thread::sleep(Duration::from_millis(delay_ms));
    }
    let _ = stream.write_all(&handling.banner);
    let _ = stream.shutdown(Shutdown::Both);
    Ok(handling.input)
}

pub fn serve_decoy() -> Result<(), ContainError> {
    let mut bound = 0u32;
    for port in DECOY_TCP_PORTS {
        let Ok(listener) = TcpListener::bind(("0.0.0.0", *port)) else {
            continue;
        };
        bound += 1;
        let port = *port;
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let peer = conn
                    .peer_addr()
                    .map(|addr| addr.to_string())
                    .unwrap_or_else(|_| "unknown".into());
                let _ = serve_socket(conn, &peer, port, None);
            }
        });
    }
    if bound == 0 {
        return Err(ContainError::Io);
    }
    loop {
        std::thread::park();
    }
}

pub fn listen_once(bind: &str, logical_port: u16) -> Result<ChainInput, ContainError> {
    let listener = TcpListener::bind(bind).map_err(|_| ContainError::Io)?;
    let (stream, peer) = listener.accept().map_err(|_| ContainError::Io)?;
    serve_socket(stream, &peer.to_string(), logical_port, Some(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmdline() -> String {
        "quiet intel_iommu=on amd_iommu=force_isolation iommu.strict=1 iommu=force efi=disable_early_pci_dma nosmt".into()
    }

    #[test]
    fn strict_iommu_usb_and_thunderbolt_policy() {
        assert!(iommu_strict(&cmdline()));
        assert!(!iommu_strict("quiet intel_iommu=on"));
        assert!(usb_default_deny(
            "allow id 1d6b:*\nallow with-interface one-of { 03:*:* }\nblock\n"
        ));
        assert!(!usb_default_deny("allow\n"));
        assert!(thunderbolt_default_deny("[config]\nAuthMode = disabled\n"));
        assert!(!thunderbolt_default_deny("[config]\nAuthMode = enabled\n"));
    }

    #[test]
    fn shared_nic_is_explained_and_the_only_port_is_kept() {
        let pci = "\
00:16.0 Communication controller: Intel Corporation Management Engine Interface\n\
00:1f.6 Ethernet controller: Intel Corporation Ethernet Connection (14) I219-LM\n";
        let (amt, _vpro, _ism, _dash, shared, other) = management_flags(pci);
        assert!(shared);
        assert!(!other);
        let text = recommendation(shared, other, true);
        assert!(text.contains("USB or PCIe"));
        assert!(text.contains("will not disable the only network port"));
        assert_eq!(
            authorize_unprovision(true, "DISABLE", true, false),
            Err(ContainError::OnlyNic)
        );
        assert_eq!(
            authorize_unprovision(true, "disable", true, true),
            Err(ContainError::ConfirmationRequired)
        );
        assert_eq!(
            authorize_unprovision(false, "DISABLE", false, false),
            Err(ContainError::NothingToDisable)
        );
        let auth = authorize_unprovision(true, "DISABLE", true, true).unwrap();
        let argv = unprovision_argv(&auth);
        assert_eq!(
            argv[0],
            vec!["meshcmd".to_string(), "AmtUnprovision".to_string()]
        );
        assert!(!amt || pci.to_ascii_lowercase().contains("management engine"));
        let report = report_from(&Snapshot {
            cmdline: cmdline(),
            usbguard_rules: "block\n".into(),
            bolt_config: "AuthMode = disabled\n".into(),
            pci: pci.into(),
            iommu_groups: vec![("1".into(), "0000:01:00.0".into())],
            usb_devices: vec!["2: block id 1234:5678".into()],
            decoy_disabled: false,
        });
        assert!(report.iommu_strict);
        assert!(report.decoy_enabled);
        assert!(report.honest_limit.contains("cannot be sandboxed"));
        assert!(decoy_enabled(false));
        assert!(!decoy_enabled(true));
    }

    #[test]
    fn decoy_hashes_payload_and_does_not_keep_or_echo_it() {
        let payload = b"UNIQUE-ATTACKER-BYTES";
        let handling = handle_attempt("203.0.113.8", 16992, "tcp", payload, 10);
        assert_eq!(handling.input.source, "203.0.113.8");
        assert!(!handling
            .banner
            .windows(payload.len())
            .any(|window| window == payload));
        assert_ne!(handling.input.payload_sha256, "UNIQUE-ATTACKER-BYTES");
        let other = handle_attempt("203.0.113.8", 16992, "tcp", b"different-bytes-here!!", 10);
        assert_eq!(handling.delay_ms, tarpit_delay_ms(payload.len()));
        assert_eq!(
            other.delay_ms,
            tarpit_delay_ms(b"different-bytes-here!!".len())
        );
        assert_ne!(handling.input.payload_sha256, other.input.payload_sha256);
        assert_eq!(tarpit_delay_ms(0), 1_500);
        assert_eq!(tarpit_delay_ms(10_000), 8_000);
        let mut chain = Chain::default();
        chain.append(handling.input.clone());
        chain.append(handle_attempt("203.0.113.9", 623, "udp", b"more", 11).input);
        chain.verify().unwrap();
        chain.records[1].hash = "00".into();
        assert_eq!(chain.verify(), Err(ContainError::Chain));
        let stored = serde_json::to_string(&chain.records[0]).unwrap();
        assert!(!stored.contains("UNIQUE-ATTACKER-BYTES"));
        let mut fresh = Chain::default();
        let line = serde_json::to_string(&handling.input).unwrap();
        commit_line(&mut fresh, &line).unwrap();
        assert!(commit_line(&mut fresh, r#"{"payload":"UNIQUE-ATTACKER-BYTES"}"#).is_err());
    }

    #[test]
    fn listener_replies_with_a_banner_and_not_the_payload() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (stream, peer) = listener.accept().unwrap();
            serve_socket(stream, &peer.to_string(), 5900, Some(0)).unwrap()
        });
        let mut client = TcpStream::connect(address).unwrap();
        client.write_all(b"UNIQUE-ATTACKER-BYTES").unwrap();
        client.shutdown(Shutdown::Write).unwrap();
        let mut body = Vec::new();
        client.read_to_end(&mut body).unwrap();
        let input = server.join().unwrap();
        assert!(!body
            .windows(b"UNIQUE-ATTACKER-BYTES".len())
            .any(|window| window == b"UNIQUE-ATTACKER-BYTES"));
        assert!(body.windows(b"RFB".len()).any(|window| window == b"RFB"));
        assert_eq!(input.port, 5900);
        assert_eq!(input.payload_sha256.len(), 64);
    }

    #[test]
    fn shipped_containment_files_match_the_policy() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let kargs =
            std::fs::read_to_string(root.join("os/usr/lib/bootc/kargs.d/10-surfos-hardening.toml"))
                .unwrap();
        assert!(kargs.contains("iommu.strict=1"));
        assert!(kargs.contains("intel_iommu=on"));
        assert!(kargs.contains("amd_iommu=force_isolation"));
        assert!(kargs.contains("efi=disable_early_pci_dma"));
        let nft = std::fs::read_to_string(root.join("os/etc/nftables.conf")).unwrap();
        assert!(nft.contains("policy drop"));
        for port in DECOY_TCP_PORTS {
            assert!(nft.contains(&port.to_string()), "missing decoy port {port}");
        }
        let bolt = std::fs::read_to_string(root.join("os/usr/lib/surfos/boltd.conf")).unwrap();
        assert!(thunderbolt_default_deny(&bolt));
        let usb = std::fs::read_to_string(root.join("os/etc/usbguard/rules.conf")).unwrap();
        assert!(usb_default_deny(&usb));
    }
}
