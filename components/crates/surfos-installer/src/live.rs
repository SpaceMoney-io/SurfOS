// SPDX-License-Identifier: Apache-2.0
//! Disk inventory and the kickstart written only after ERASE.
//!
//! A blank NVMe or SATA disk is a valid target. Removable disks and optical
//! drives are not, so the installer stick is not offered as the destination.
//! The CI-only path is a separate gate and is not implied by this module.

use std::fs;
use std::path::Path;

use crate::{authorize_wipe, InstallError, Mode, ERASE_PHRASE};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockDisk {
    pub name: String,
    pub model: String,
    pub bytes: u64,
    pub removable: bool,
    pub blank: bool,
}

pub fn usable_targets(disks: &[BlockDisk]) -> Vec<&BlockDisk> {
    disks
        .iter()
        .filter(|disk| !disk.removable && crate::is_whole_disk(&format!("/dev/{}", disk.name)))
        .collect()
}

pub fn read_block_devices(sys_block: &Path) -> Result<Vec<BlockDisk>, InstallError> {
    let mut disks = Vec::new();
    let entries = fs::read_dir(sys_block).map_err(|_| InstallError::Io)?;
    for entry in entries {
        let entry = entry.map_err(|_| InstallError::Io)?;
        let name = entry.file_name().to_string_lossy().to_string();
        if skip_name(&name) {
            continue;
        }
        let base = entry.path();
        let sectors = read_u64(&base.join("size"))?;
        let removable = read_u64(&base.join("removable")).unwrap_or(0) == 1;
        let model = read_trimmed(&base.join("device/model"))
            .or_else(|| read_trimmed(&base.join("device/vendor")))
            .unwrap_or_else(|| "unknown disk".into());
        let blank = !has_partition(&base, &name);
        disks.push(BlockDisk {
            name,
            model,
            bytes: sectors.saturating_mul(512),
            removable,
            blank,
        });
    }
    disks.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(disks)
}

fn skip_name(name: &str) -> bool {
    name.starts_with("loop")
        || name.starts_with("ram")
        || name.starts_with("zram")
        || name.starts_with("sr")
        || name.starts_with("fd")
        || name.starts_with("dm-")
}

fn has_partition(base: &Path, name: &str) -> bool {
    let Ok(entries) = fs::read_dir(base) else {
        return false;
    };
    entries.filter_map(|entry| entry.ok()).any(|entry| {
        let child = entry.file_name().to_string_lossy().to_string();
        let rest = child.get(name.len()..).unwrap_or("");
        child.starts_with(name)
            && rest
                .chars()
                .next()
                .is_some_and(|ch| ch == 'p' || ch.is_ascii_digit())
    })
}

fn read_u64(path: &Path) -> Result<u64, InstallError> {
    let text = fs::read_to_string(path).map_err(|_| InstallError::Io)?;
    text.trim().parse().map_err(|_| InstallError::Io)
}

fn read_trimmed(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub fn format_gib(bytes: u64) -> String {
    let gib = bytes as f64 / 1024.0 / 1024.0 / 1024.0;
    format!("{gib:.1} GiB")
}

pub fn valid_account(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() => {}
        _ => return false,
    }
    !name.is_empty()
        && name.len() <= 32
        && name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

pub fn live_kickstart(disk: &str, account: &str, passphrase: &str) -> Result<String, InstallError> {
    if !crate::is_whole_disk(&format!("/dev/{disk}")) {
        return Err(InstallError::NotWholeDisk);
    }
    if !valid_account(account) {
        return Err(InstallError::Refused);
    }
    if passphrase.is_empty()
        || passphrase.len() < 8
        || passphrase
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '"' | '\\' | '\''))
    {
        return Err(InstallError::Refused);
    }
    Ok(format!(
        "zerombr\nclearpart --all --initlabel --drives={disk}\nautopart --type=lvm --encrypted --passphrase={passphrase} --luks-version=luks2\nuser --name={account} --groups=surfos --password={passphrase}\n"
    ))
}

pub fn confirm_live(
    phrase: &str,
    disk: &str,
    serial: &str,
    execute: bool,
) -> Result<String, InstallError> {
    let mode = Mode::from_execute_flag(execute);
    let _auth = authorize_wipe(
        phrase,
        &[format!("/dev/{disk}")],
        &[serial.to_string()],
        mode,
    )?;
    if phrase.trim() != ERASE_PHRASE {
        return Err(InstallError::ConfirmationRequired);
    }
    Ok(phrase.trim().to_string())
}

pub fn unattended_allowed(fw_cfg_ready: bool, ci_image: bool) -> bool {
    fw_cfg_ready && ci_image
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &std::path::Path, text: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, text).unwrap();
    }

    #[test]
    fn blank_internal_disks_are_offered_and_the_stick_is_not() {
        let root = tempfile::tempdir().unwrap();
        let block = root.path().join("block");
        write(&block.join("nvme0n1/size"), "209715200\n");
        write(&block.join("nvme0n1/removable"), "0\n");
        write(&block.join("nvme0n1/device/model"), "Samsung SSD 990\n");
        write(&block.join("sda/size"), "78125000\n");
        write(&block.join("sda/removable"), "1\n");
        write(&block.join("sda/device/model"), "Flash Drive\n");
        write(&block.join("sr0/size"), "8388608\n");
        write(&block.join("sr0/removable"), "1\n");
        write(&block.join("vda/size"), "104857600\n");
        write(&block.join("vda/removable"), "0\n");
        write(&block.join("vda/vda1/size"), "2048\n");
        let disks = read_block_devices(&block).unwrap();
        assert!(disks.iter().all(|disk| disk.name != "sr0"));
        let targets = usable_targets(&disks);
        let names: Vec<_> = targets.iter().map(|disk| disk.name.as_str()).collect();
        assert_eq!(names, vec!["nvme0n1", "vda"]);
        assert!(targets
            .iter()
            .any(|disk| disk.name == "nvme0n1" && disk.blank));
        assert!(targets.iter().any(|disk| disk.name == "vda" && !disk.blank));
        assert!(format_gib(10u64 << 30).contains("GiB"));
    }

    #[test]
    fn kickstart_requires_erase_and_omits_the_stamp_otherwise() {
        assert!(confirm_live("erase", "nvme0n1", "Samsung", true).is_err());
        assert!(confirm_live("ERASE", "nvme0n1", "Samsung", false).is_ok());
        let text = live_kickstart("nvme0n1", "surfer", "correct-horse").unwrap();
        assert!(text.contains("clearpart --all --initlabel --drives=nvme0n1"));
        assert!(text.contains("--luks-version=luks2"));
        assert!(live_kickstart("nvme0n1p1", "surfer", "correct-horse").is_err());
        assert!(live_kickstart("nvme0n1", "Surfer", "correct-horse").is_err());
        assert!(!unattended_allowed(true, false));
        assert!(!unattended_allowed(false, true));
        assert!(unattended_allowed(true, true));
    }
}
