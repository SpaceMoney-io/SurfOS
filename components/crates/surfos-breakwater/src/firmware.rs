// SPDX-License-Identifier: Apache-2.0
//! Firmware hardening.
//!
//! Read-only checks run on every machine. Writing firmware requires a board
//! on the curated list, AC power, a battery above 50% when one is present,
//! a firmware backup of at least 1 MiB, and the phrase REFLASH. Unknown
//! boards are refused. No report from this module says that every backdoor
//! was removed.

use serde::Serialize;
use thiserror::Error;

pub const REFLASH_PHRASE: &str = "REFLASH";
pub const MIN_BACKUP_BYTES: u64 = 1024 * 1024;

pub const HONEST_LIMIT: &str = "\
What follows is what SurfOS could verify, offer to replace, or leave \
unverifiable on this computer. CPU microcode and a management engine on a \
board that is not on the known-safe list cannot be fully removed by \
software. This report is not a claim that every backdoor is gone.";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum FwError {
    #[error("this board is not on the SurfOS list, so no firmware will be written")]
    UnknownBoard,
    #[error("this action is not supported on this board")]
    Unsupported,
    #[error("type REFLASH to confirm a firmware write")]
    ConfirmationRequired,
    #[error("save a firmware backup of at least 1 MiB before writing")]
    BackupRequired,
    #[error("connect AC power before writing firmware")]
    AcRequired,
    #[error("charge the battery above 50% before writing firmware")]
    BatteryLow,
    #[error("the battery could not be read, so firmware will not be written")]
    BatteryUnknown,
    #[error(
        "a display option ROM may need the current keys; acknowledge that before replacing them"
    )]
    OptionRom,
    #[error("no reproducible firmware digest is pinned for this board")]
    DigestRequired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenProject {
    Coreboot,
    Dasharo,
    Libreboot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashKind {
    VendorSigned,
    OpenFirmware,
    ManagementEngineHap,
    SecureBootKeys,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Board {
    pub vendor: &'static str,
    pub product: &'static str,
    pub open: Option<OpenProject>,
    pub hap_safe: bool,
    pub lvfs_vendor_firmware: bool,
    pub note: &'static str,
}

/// Curated from public coreboot, Dasharo, Libreboot, and me_cleaner notes.
/// A missing board is a refusal, not a guess. HAP is offered only where the
/// upstream me_cleaner manual's tested range (through ME 11) and a specific
/// machine agree. Newer management engines are reported and left unchanged.
const BOARDS: &[Board] = &[
    Board {
        vendor: "micro-star",
        product: "pro z690-a wifi",
        open: Some(OpenProject::Dasharo),
        hap_safe: false,
        lvfs_vendor_firmware: true,
        note: "Dasharo publishes a reproducible firmware and LVFS updates for this board.",
    },
    Board {
        vendor: "micro-star",
        product: "pro z790-p wifi",
        open: Some(OpenProject::Dasharo),
        hap_safe: false,
        lvfs_vendor_firmware: true,
        note: "Dasharo target. The management engine is not on the HAP-safe list.",
    },
    Board {
        vendor: "novacustom",
        product: "nv41",
        open: Some(OpenProject::Dasharo),
        hap_safe: false,
        lvfs_vendor_firmware: true,
        note: "Dasharo target with LVFS updates.",
    },
    Board {
        vendor: "novacustom",
        product: "ns51",
        open: Some(OpenProject::Dasharo),
        hap_safe: false,
        lvfs_vendor_firmware: true,
        note: "Dasharo target with LVFS updates.",
    },
    Board {
        vendor: "novacustom",
        product: "ns70",
        open: Some(OpenProject::Dasharo),
        hap_safe: false,
        lvfs_vendor_firmware: true,
        note: "Dasharo target with LVFS updates.",
    },
    Board {
        vendor: "protectli",
        product: "vp2420",
        open: Some(OpenProject::Dasharo),
        hap_safe: false,
        lvfs_vendor_firmware: true,
        note: "Dasharo target.",
    },
    Board {
        vendor: "protectli",
        product: "vp4630",
        open: Some(OpenProject::Dasharo),
        hap_safe: false,
        lvfs_vendor_firmware: true,
        note: "Dasharo target.",
    },
    Board {
        vendor: "protectli",
        product: "vp4650",
        open: Some(OpenProject::Dasharo),
        hap_safe: false,
        lvfs_vendor_firmware: true,
        note: "Dasharo target.",
    },
    Board {
        vendor: "protectli",
        product: "vp4670",
        open: Some(OpenProject::Dasharo),
        hap_safe: false,
        lvfs_vendor_firmware: true,
        note: "Dasharo target.",
    },
    Board {
        vendor: "lenovo",
        product: "thinkpad x200",
        open: Some(OpenProject::Libreboot),
        hap_safe: false,
        lvfs_vendor_firmware: false,
        note: "Libreboot target. SurfOS will not write a vendor firmware over it.",
    },
    Board {
        vendor: "lenovo",
        product: "thinkpad t400",
        open: Some(OpenProject::Libreboot),
        hap_safe: false,
        lvfs_vendor_firmware: false,
        note: "Libreboot target.",
    },
    Board {
        vendor: "lenovo",
        product: "thinkpad t500",
        open: Some(OpenProject::Libreboot),
        hap_safe: false,
        lvfs_vendor_firmware: false,
        note: "Libreboot target.",
    },
    Board {
        vendor: "lenovo",
        product: "thinkpad x60",
        open: Some(OpenProject::Libreboot),
        hap_safe: false,
        lvfs_vendor_firmware: false,
        note: "Libreboot target.",
    },
    Board {
        vendor: "lenovo",
        product: "thinkpad t60",
        open: Some(OpenProject::Libreboot),
        hap_safe: false,
        lvfs_vendor_firmware: false,
        note: "Libreboot target.",
    },
    Board {
        vendor: "lenovo",
        product: "thinkpad x220",
        open: Some(OpenProject::Coreboot),
        hap_safe: true,
        lvfs_vendor_firmware: false,
        note: "coreboot target. HAP/AltMeDisable is offered because this generation is in the me_cleaner tested range.",
    },
    Board {
        vendor: "lenovo",
        product: "thinkpad x230",
        open: Some(OpenProject::Coreboot),
        hap_safe: true,
        lvfs_vendor_firmware: false,
        note: "coreboot target. HAP/AltMeDisable is on the known-safe list.",
    },
    Board {
        vendor: "lenovo",
        product: "thinkpad t430",
        open: Some(OpenProject::Coreboot),
        hap_safe: true,
        lvfs_vendor_firmware: false,
        note: "coreboot target. HAP/AltMeDisable is on the known-safe list.",
    },
    Board {
        vendor: "purism",
        product: "librem 14",
        open: Some(OpenProject::Coreboot),
        hap_safe: false,
        lvfs_vendor_firmware: true,
        note: "Ships open firmware. SurfOS does not run me_cleaner against it.",
    },
    Board {
        vendor: "purism",
        product: "librem mini",
        open: Some(OpenProject::Coreboot),
        hap_safe: false,
        lvfs_vendor_firmware: true,
        note: "Ships open firmware. SurfOS does not run me_cleaner against it.",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryPower {
    Absent,
    Percent(u8),
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gates {
    pub on_ac: bool,
    pub battery: BatteryPower,
    pub backup_bytes: u64,
    pub phrase: String,
    pub option_rom_risk: bool,
    pub option_rom_acknowledged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlashAuthorization {
    kind: FlashKind,
    product: String,
}

impl FlashAuthorization {
    pub fn kind(&self) -> FlashKind {
        self.kind
    }

    pub fn product(&self) -> &str {
        &self.product
    }
}

pub fn find_board(vendor: &str, product: &str) -> Option<&'static Board> {
    let vendor = vendor.to_ascii_lowercase();
    let product = product.to_ascii_lowercase();
    BOARDS.iter().find(|board| {
        vendor_matches(&vendor, board.vendor) && contains_bounded(&product, board.product)
    })
}

fn vendor_matches(hay: &str, needle: &str) -> bool {
    contains_bounded(hay, needle) || (needle == "micro-star" && contains_bounded(hay, "msi"))
}

fn contains_bounded(hay: &str, needle: &str) -> bool {
    hay.match_indices(needle).any(|(index, _)| {
        let end = index + needle.len();
        let before = index == 0 || !hay.as_bytes()[index - 1].is_ascii_alphanumeric();
        let after = end == hay.len() || !hay.as_bytes()[end].is_ascii_alphanumeric();
        before && after
    })
}

pub fn authorize_flash(
    board: Option<&Board>,
    kind: FlashKind,
    gates: &Gates,
) -> Result<FlashAuthorization, FwError> {
    let Some(board) = board else {
        return Err(FwError::UnknownBoard);
    };
    let supported = match kind {
        FlashKind::VendorSigned => board.lvfs_vendor_firmware,
        FlashKind::OpenFirmware => board.open.is_some(),
        FlashKind::ManagementEngineHap => board.hap_safe,
        FlashKind::SecureBootKeys => true,
    };
    if !supported {
        return Err(FwError::Unsupported);
    }
    if gates.phrase.trim() != REFLASH_PHRASE {
        return Err(FwError::ConfirmationRequired);
    }
    if gates.backup_bytes < MIN_BACKUP_BYTES {
        return Err(FwError::BackupRequired);
    }
    if !gates.on_ac {
        return Err(FwError::AcRequired);
    }
    match gates.battery {
        BatteryPower::Unknown => return Err(FwError::BatteryUnknown),
        BatteryPower::Percent(percent) if percent <= 50 => return Err(FwError::BatteryLow),
        BatteryPower::Percent(_) | BatteryPower::Absent => {}
    }
    if kind == FlashKind::SecureBootKeys && gates.option_rom_risk && !gates.option_rom_acknowledged
    {
        return Err(FwError::OptionRom);
    }
    Ok(FlashAuthorization {
        kind,
        product: board.product.to_string(),
    })
}

pub fn vendor_update_argv(
    auth: &FlashAuthorization,
    device_id: &str,
) -> Result<Vec<String>, FwError> {
    if auth.kind != FlashKind::VendorSigned {
        return Err(FwError::Unsupported);
    }
    if device_id.is_empty()
        || device_id
            .chars()
            .any(|ch| ch.is_whitespace() || ch == '-' && device_id.starts_with('-'))
    {
        return Err(FwError::Unsupported);
    }
    let argv = vec!["fwupdmgr".into(), "update".into(), device_id.into()];
    if argv.iter().any(|arg: &String| {
        arg == "--force"
            || arg.contains("no-security")
            || arg.contains("allow-reinstall")
            || arg.contains("ignore-checksum")
    }) {
        return Err(FwError::Unsupported);
    }
    Ok(argv)
}

pub fn hap_argv(
    auth: &FlashAuthorization,
    backup: &str,
    output: &str,
) -> Result<Vec<Vec<String>>, FwError> {
    if auth.kind != FlashKind::ManagementEngineHap {
        return Err(FwError::Unsupported);
    }
    if backup.is_empty() || output.is_empty() || backup == output {
        return Err(FwError::BackupRequired);
    }
    Ok(vec![
        vec![
            "me_cleaner".into(),
            "--soft-disable-only".into(),
            "--output".into(),
            output.into(),
            backup.into(),
        ],
        vec![
            "flashrom".into(),
            "-p".into(),
            "internal".into(),
            "-w".into(),
            output.into(),
        ],
    ])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenOffer {
    pub project: &'static str,
    pub upstream: &'static str,
    pub note: &'static str,
    pub flash: Option<Vec<String>>,
}

pub fn open_offer(board: &Board, digest: Option<&str>) -> Result<OpenOffer, FwError> {
    let project = board.open.ok_or(FwError::Unsupported)?;
    let (name, upstream) = match project {
        OpenProject::Coreboot => ("coreboot", "https://coreboot.org/"),
        OpenProject::Dasharo => ("Dasharo", "https://docs.dasharo.com/"),
        OpenProject::Libreboot => ("Libreboot", "https://libreboot.org/"),
    };
    let flash = match digest {
        None => None,
        Some(_) => {
            return Err(FwError::DigestRequired);
        }
    };
    Ok(OpenOffer {
        project: name,
        upstream,
        note: board.note,
        flash,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyAction {
    pub variable: String,
    pub owner: String,
    pub delete: bool,
}

pub fn secure_boot_plan(
    auth: &FlashAuthorization,
    keys: &[KeyAction],
) -> Result<Vec<KeyAction>, FwError> {
    if auth.kind != FlashKind::SecureBootKeys {
        return Err(FwError::Unsupported);
    }
    Ok(keys
        .iter()
        .map(|key| {
            let mut copy = key.clone();
            copy.delete = key.owner.to_ascii_lowercase().contains("microsoft");
            copy
        })
        .collect())
}

pub fn option_rom_risk(pci: &str) -> bool {
    pci.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        let display = lower.contains("vga")
            || lower.contains("3d controller")
            || lower.contains("display controller");
        let foreign = lower.contains("nvidia") || lower.contains("radeon") || lower.contains("amd");
        display && foreign
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HashCheck {
    pub name: String,
    pub match_state: String,
    pub detail: String,
}

pub fn compare_checksums(name: &str, current: &str, known_good: Option<&str>) -> HashCheck {
    match known_good {
        None => HashCheck {
            name: name.into(),
            match_state: "unverifiable".into(),
            detail: "no known-good checksum was published for this firmware".into(),
        },
        Some(good) if good.eq_ignore_ascii_case(current) && !good.is_empty() => HashCheck {
            name: name.into(),
            match_state: "match".into(),
            detail: "checksum matches the known-good value".into(),
        },
        Some(_) => HashCheck {
            name: name.into(),
            match_state: "mismatch".into(),
            detail: "checksum does not match the known-good value".into(),
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HsiAttr {
    pub id: String,
    pub result: String,
}

pub fn parse_hsi(json_text: &str) -> Vec<HsiAttr> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json_text) else {
        return Vec::new();
    };
    let Some(items) = value
        .get("HostSecurityAttributes")
        .and_then(|item| item.as_array())
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            Some(HsiAttr {
                id: item.get("AppstreamId")?.as_str()?.to_string(),
                result: item
                    .get("HsiResult")
                    .and_then(|value| value.as_str())
                    .unwrap_or("unknown")
                    .to_string(),
            })
        })
        .collect()
}

pub fn bios_write_protect(attrs: &[HsiAttr]) -> &'static str {
    match attrs
        .iter()
        .find(|attr| attr.id == "org.fwupd.hsi.Spi.BiosWe")
        .map(|attr| attr.result.as_str())
    {
        Some("locked") | Some("not-enabled") => "write-protect looks enabled",
        Some("not-locked") | Some("enabled") => "firmware write-enable looks open",
        Some(_) => "firmware write-protect state is unverifiable",
        None => "firmware write-protect was not reported",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PcrChange {
    pub index: u32,
    pub was: String,
    pub now: String,
}

pub fn pcr_changes(baseline: &[(u32, String)], current: &[(u32, String)]) -> Vec<PcrChange> {
    let watch = [0u32, 2, 4, 7];
    watch
        .into_iter()
        .filter_map(|index| {
            let was = baseline
                .iter()
                .find(|(item, _)| *item == index)
                .map(|(_, value)| value.clone());
            let now = current
                .iter()
                .find(|(item, _)| *item == index)
                .map(|(_, value)| value.clone());
            match (was, now) {
                (Some(was), Some(now)) if was.eq_ignore_ascii_case(&now) => None,
                (Some(was), Some(now)) => Some(PcrChange { index, was, now }),
                (Some(was), None) => Some(PcrChange {
                    index,
                    was,
                    now: "missing".into(),
                }),
                (None, _) => None,
            }
        })
        .collect()
}

pub fn engine_status(pci: &str) -> (bool, bool) {
    let lower = pci.to_ascii_lowercase();
    let me =
        lower.contains("management engine") || lower.contains(" mei") || lower.contains("heci");
    let psp = lower.contains("platform security processor") || lower.contains(" psp");
    (me, psp)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FirmwareReport {
    pub honest_limit: &'static str,
    pub board: String,
    pub known_board: bool,
    pub verified: Vec<String>,
    pub offered: Vec<String>,
    pub replaced: Vec<String>,
    pub disabled: Vec<String>,
    pub unverifiable: Vec<String>,
}

pub fn describe(
    vendor: &str,
    product: &str,
    checks: &[HashCheck],
    me_present: bool,
    psp_present: bool,
    write_protect: &str,
) -> FirmwareReport {
    let board = find_board(vendor, product);
    let mut verified = Vec::new();
    let mut unverifiable = Vec::new();
    for check in checks {
        match check.match_state.as_str() {
            "match" => verified.push(format!("{}: {}", check.name, check.detail)),
            _ => unverifiable.push(format!("{}: {}", check.name, check.detail)),
        }
    }
    unverifiable.push(write_protect.to_string());
    if me_present {
        unverifiable.push(
            "Intel management engine interface is visible. Presence is not proof of a backdoor, and absence is not proof one is gone.".into(),
        );
    } else {
        unverifiable.push(
            "no Intel management engine interface was visible to the operating system".into(),
        );
    }
    if psp_present {
        unverifiable.push(
            "AMD platform security processor is visible. SurfOS can report it and cannot remove it from an unsupported board.".into(),
        );
    }
    let mut offered = Vec::new();
    if let Some(board) = board {
        if board.lvfs_vendor_firmware {
            offered.push("vendor-signed firmware update through fwupd, after REFLASH".into());
        }
        if let Some(project) = board.open {
            offered.push(format!(
                "open firmware ({project:?}) is documented for this board; SurfOS will not flash it until a reproducible digest is pinned"
            ));
        }
        if board.hap_safe {
            offered.push(
                "HAP/AltMeDisable through me_cleaner --soft-disable-only, after REFLASH, AC power, and a backup".into(),
            );
        } else {
            unverifiable.push("management-engine neutering is not offered on this board".into());
        }
        verified.push(board.note.to_string());
    } else {
        unverifiable.push(
            "this computer is not on the SurfOS board list, so no firmware will be written".into(),
        );
    }
    FirmwareReport {
        honest_limit: HONEST_LIMIT,
        board: format!("{vendor} {product}"),
        known_board: board.is_some(),
        verified,
        offered,
        replaced: Vec::new(),
        disabled: Vec::new(),
        unverifiable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gates(phrase: &str, ac: bool, battery: BatteryPower, backup: u64) -> Gates {
        Gates {
            on_ac: ac,
            battery,
            backup_bytes: backup,
            phrase: phrase.into(),
            option_rom_risk: false,
            option_rom_acknowledged: false,
        }
    }

    #[test]
    fn unknown_board_is_refused_even_when_every_other_gate_passes() {
        let gates = gates("REFLASH", true, BatteryPower::Absent, MIN_BACKUP_BYTES);
        assert_eq!(
            authorize_flash(None, FlashKind::VendorSigned, &gates),
            Err(FwError::UnknownBoard)
        );
        assert_eq!(
            authorize_flash(None, FlashKind::ManagementEngineHap, &gates),
            Err(FwError::UnknownBoard)
        );
    }

    #[test]
    fn flash_requires_phrase_backup_ac_and_battery() {
        let board = find_board("Lenovo", "ThinkPad X220").unwrap();
        assert!(board.hap_safe);
        assert_eq!(
            authorize_flash(
                Some(board),
                FlashKind::ManagementEngineHap,
                &gates("reflash", true, BatteryPower::Percent(90), MIN_BACKUP_BYTES)
            ),
            Err(FwError::ConfirmationRequired)
        );
        assert_eq!(
            authorize_flash(
                Some(board),
                FlashKind::ManagementEngineHap,
                &gates("REFLASH", true, BatteryPower::Percent(90), 10)
            ),
            Err(FwError::BackupRequired)
        );
        assert_eq!(
            authorize_flash(
                Some(board),
                FlashKind::ManagementEngineHap,
                &gates(
                    "REFLASH",
                    false,
                    BatteryPower::Percent(90),
                    MIN_BACKUP_BYTES
                )
            ),
            Err(FwError::AcRequired)
        );
        assert_eq!(
            authorize_flash(
                Some(board),
                FlashKind::ManagementEngineHap,
                &gates("REFLASH", true, BatteryPower::Percent(50), MIN_BACKUP_BYTES)
            ),
            Err(FwError::BatteryLow)
        );
        assert_eq!(
            authorize_flash(
                Some(board),
                FlashKind::ManagementEngineHap,
                &gates("REFLASH", true, BatteryPower::Unknown, MIN_BACKUP_BYTES)
            ),
            Err(FwError::BatteryUnknown)
        );
        let auth = authorize_flash(
            Some(board),
            FlashKind::ManagementEngineHap,
            &gates("REFLASH", true, BatteryPower::Percent(51), MIN_BACKUP_BYTES),
        )
        .unwrap();
        let argv = hap_argv(&auth, "backup.rom", "out.rom").unwrap();
        assert_eq!(argv[0][1], "--soft-disable-only");
        assert!(authorize_flash(
            Some(board),
            FlashKind::VendorSigned,
            &gates("REFLASH", true, BatteryPower::Absent, MIN_BACKUP_BYTES)
        )
        .is_err());
    }

    #[test]
    fn open_firmware_is_offered_and_not_flashed_without_a_pinned_digest() {
        let board = find_board("NovaCustom", "NV41 Series").unwrap();
        let offer = open_offer(board, None).unwrap();
        assert!(offer.flash.is_none());
        assert_eq!(offer.project, "Dasharo");
        assert_eq!(open_offer(board, Some("abc")), Err(FwError::DigestRequired));
        let report = describe(
            "NovaCustom",
            "NV41",
            &[],
            false,
            false,
            "firmware write-protect was not reported",
        );
        assert!(report.known_board);
        assert!(report.replaced.is_empty());
        assert!(report.honest_limit.contains("unverifiable"));
        let unknown = describe(
            "Framework",
            "Laptop 13",
            &[],
            true,
            false,
            "firmware write-protect was not reported",
        );
        assert!(!unknown.known_board);
        assert!(unknown
            .unverifiable
            .iter()
            .any(|line| line.contains("not on the SurfOS board list")));
    }

    #[test]
    fn checksums_hsi_option_roms_and_pcrs() {
        assert_eq!(
            compare_checksums("system", "aa", Some("bb")).match_state,
            "mismatch"
        );
        assert_eq!(
            compare_checksums("system", "aa", Some("AA")).match_state,
            "match"
        );
        assert_eq!(
            compare_checksums("system", "aa", None).match_state,
            "unverifiable"
        );
        let attrs = parse_hsi(
            r#"{"HostSecurityAttributes":[{"AppstreamId":"org.fwupd.hsi.Spi.BiosWe","HsiResult":"locked"}]}"#,
        );
        assert_eq!(bios_write_protect(&attrs), "write-protect looks enabled");
        assert!(option_rom_risk(
            "01:00.0 VGA compatible controller: NVIDIA Corporation Device"
        ));
        assert!(!option_rom_risk(
            "00:02.0 VGA compatible controller: Intel Corporation Device"
        ));
        let changes = pcr_changes(&[(0, "aa".into()), (7, "bb".into())], &[(0, "zz".into())]);
        assert!(changes.iter().any(|change| change.index == 0));
        assert!(changes
            .iter()
            .any(|change| change.index == 7 && change.now == "missing"));
        let board = find_board("MSI", "PRO Z690-A WIFI DDR4").unwrap();
        let mut gates = gates("REFLASH", true, BatteryPower::Absent, MIN_BACKUP_BYTES);
        gates.option_rom_risk = true;
        assert_eq!(
            authorize_flash(Some(board), FlashKind::SecureBootKeys, &gates),
            Err(FwError::OptionRom)
        );
        gates.option_rom_acknowledged = true;
        let auth = authorize_flash(Some(board), FlashKind::SecureBootKeys, &gates).unwrap();
        let plan = secure_boot_plan(
            &auth,
            &[
                KeyAction {
                    variable: "KEK".into(),
                    owner: "Microsoft Corporation".into(),
                    delete: false,
                },
                KeyAction {
                    variable: "db".into(),
                    owner: "SurfOS".into(),
                    delete: false,
                },
            ],
        )
        .unwrap();
        assert!(plan[0].delete);
        assert!(!plan[1].delete);
    }
}
