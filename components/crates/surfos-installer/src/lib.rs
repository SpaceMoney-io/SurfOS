// SPDX-License-Identifier: Apache-2.0
//! SurfOS install flow.
//!
//! Nothing in this crate wipes a disk unless the operator typed `ERASE` and
//! selected execute mode. Dry-run builds the same plan and does not call a
//! disk writer. There is no default that skips the phrase.

#![cfg_attr(not(windows), forbid(unsafe_code))]

pub mod image;
pub mod live;
pub mod machine;
pub mod stage;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const ERASE_PHRASE: &str = "ERASE";
pub const PRODUCT: &str = "SurfOS Installer";

pub const ERASE_WARNING: &str = "\
This will ERASE THE ENTIRE DRIVE.\n\
\n\
Every partition on the selected disk will be deleted, including the current \
system, recovery tools, and boot entries. Files that were not copied to \
another drive will be gone. This cannot be undone.\n\
\n\
Type ERASE to continue. Anything else does nothing. Cancel leaves the computer as it is.";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum InstallError {
    #[error("type ERASE to confirm wiping the selected disks")]
    ConfirmationRequired,
    #[error("refusing to write the disk")]
    Refused,
    #[error("cancelled")]
    Cancelled,
    #[error("no target disk")]
    NoTarget,
    #[error("target is not a whole disk")]
    NotWholeDisk,
    #[error("hardware is not compatible")]
    Incompatible,
    #[error("the image has not been verified")]
    Image,
    #[error("choose whether to copy documents, or skip that step")]
    BackupUndecided,
    #[error("the copy destination is not a removable drive")]
    BackupDestination,
    #[error("the volume-protection warning has not been acknowledged")]
    BitLocker,
    #[error("image hash does not match")]
    HashMismatch,
    #[error("image signature was rejected")]
    Signature,
    #[error("image address must use https")]
    Url,
    #[error("the staged confirmation does not match this computer")]
    SerialMismatch,
    #[error("the target disk holds the running system")]
    TargetIsRoot,
    #[error("io error")]
    Io,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    DryRun,
    Execute,
}

impl Mode {
    pub fn from_execute_flag(execute: bool) -> Self {
        if execute {
            Self::Execute
        } else {
            Self::DryRun
        }
    }

    pub fn writes(self) -> bool {
        matches!(self, Self::Execute)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WipeAuthorization {
    confirmed: bool,
    mode: Mode,
    targets: Vec<String>,
    serials: Vec<String>,
}

impl WipeAuthorization {
    pub fn confirmed(&self) -> bool {
        self.confirmed
    }

    pub fn dry_run(&self) -> bool {
        self.mode == Mode::DryRun
    }

    pub fn targets(&self) -> &[String] {
        &self.targets
    }

    pub fn serials(&self) -> &[String] {
        &self.serials
    }
}

pub fn authorize_wipe(
    phrase: &str,
    targets: &[String],
    serials: &[String],
    mode: Mode,
) -> Result<WipeAuthorization, InstallError> {
    if phrase.trim() != ERASE_PHRASE {
        return Err(InstallError::ConfirmationRequired);
    }
    if targets.is_empty() {
        return Err(InstallError::NoTarget);
    }
    for target in targets {
        if !is_whole_disk(target) {
            return Err(InstallError::NotWholeDisk);
        }
    }
    if serials.len() != targets.len() || serials.iter().any(|serial| serial.trim().is_empty()) {
        return Err(InstallError::SerialMismatch);
    }
    Ok(WipeAuthorization {
        confirmed: true,
        mode,
        targets: targets.to_vec(),
        serials: serials.to_vec(),
    })
}

pub fn is_whole_disk(name: &str) -> bool {
    if let Some(rest) = name.strip_prefix("TEST-DISK-") {
        return !rest.is_empty()
            && rest
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-');
    }
    if let Some(rest) = name
        .strip_prefix("\\\\.\\PhysicalDrive")
        .or_else(|| name.strip_prefix("PhysicalDrive"))
    {
        return !rest.is_empty() && rest.chars().all(|ch| ch.is_ascii_digit());
    }
    let Some(rest) = name.strip_prefix("/dev/") else {
        return false;
    };
    if rest.contains('/') || rest.contains('.') {
        return false;
    }
    if let Some(letter) = rest.strip_prefix("sd").or_else(|| rest.strip_prefix("vd")) {
        return letter.len() == 1 && letter.chars().all(|ch| ch.is_ascii_alphabetic());
    }
    if let Some(index) = rest.strip_prefix("nvme") {
        let Some((controller, namespace)) = index.split_once('n') else {
            return false;
        };
        return !controller.is_empty()
            && controller.chars().all(|ch| ch.is_ascii_digit())
            && !namespace.is_empty()
            && namespace.chars().all(|ch| ch.is_ascii_digit());
    }
    if let Some(index) = rest.strip_prefix("mmcblk") {
        return index.chars().all(|ch| ch.is_ascii_digit())
            && !index.contains('p')
            && !index.is_empty();
    }
    false
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskStep {
    pub program: String,
    pub args: Vec<String>,
    pub writes: bool,
}

pub fn wipe_plan(targets: &[String]) -> Vec<DiskStep> {
    let mut steps = Vec::new();
    for disk in targets {
        steps.push(step("wipefs", ["--all", disk], true));
        steps.push(step("sgdisk", ["--zap-all", disk], true));
        steps.push(DiskStep {
            program: "cryptsetup".into(),
            args: vec![
                "luksFormat".into(),
                "--type".into(),
                "luks2".into(),
                "--pbkdf".into(),
                "argon2id".into(),
                "--batch-mode".into(),
                "--key-file".into(),
                "-".into(),
                disk.clone(),
            ],
            writes: true,
        });
        steps.push(DiskStep {
            program: "bootc".into(),
            args: vec![
                "install".into(),
                "to-disk".into(),
                "--wipe".into(),
                disk.clone(),
            ],
            writes: true,
        });
    }
    steps.push(DiskStep {
        program: "efibootmgr".into(),
        args: vec!["--delete-foreign".into()],
        writes: true,
    });
    steps
}

fn step<const N: usize>(program: &str, args: [&str; N], writes: bool) -> DiskStep {
    DiskStep {
        program: program.into(),
        args: args.into_iter().map(str::to_string).collect(),
        writes,
    }
}

pub trait DiskOps {
    fn apply(&mut self, step: &DiskStep) -> Result<(), InstallError>;
}

#[derive(Debug, Default)]
pub struct RecordingDisk {
    pub applied: Vec<DiskStep>,
}

impl DiskOps for RecordingDisk {
    fn apply(&mut self, step: &DiskStep) -> Result<(), InstallError> {
        self.applied.push(step.clone());
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct BombDisk;

impl DiskOps for BombDisk {
    fn apply(&mut self, step: &DiskStep) -> Result<(), InstallError> {
        panic!(
            "disk write without an execute authorization: {} {:?}",
            step.program, step.args
        );
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WipeReport {
    pub dry_run: bool,
    pub written: bool,
    pub plan: Vec<DiskStep>,
}

pub fn apply_wipe(
    auth: &WipeAuthorization,
    disk: &mut dyn DiskOps,
) -> Result<WipeReport, InstallError> {
    if !auth.confirmed {
        return Err(InstallError::ConfirmationRequired);
    }
    let plan = wipe_plan(&auth.targets);
    if auth.dry_run() {
        return Ok(WipeReport {
            dry_run: true,
            written: false,
            plan,
        });
    }
    for item in &plan {
        disk.apply(item)?;
    }
    Ok(WipeReport {
        dry_run: false,
        written: true,
        plan,
    })
}

/// A live writer refuses to exist unless the wipe was confirmed in execute
/// mode. Calling it still does nothing unless `SURFOS_INSTALL_EXECUTE=1`,
/// which the command sets only on that path. Tests do not set it.
pub struct LiveDisk {
    targets: Vec<String>,
}

impl LiveDisk {
    pub fn open(auth: &WipeAuthorization) -> Result<Self, InstallError> {
        if !auth.confirmed() || auth.dry_run() {
            return Err(InstallError::Refused);
        }
        Ok(Self {
            targets: auth.targets().to_vec(),
        })
    }
}

impl DiskOps for LiveDisk {
    fn apply(&mut self, step: &DiskStep) -> Result<(), InstallError> {
        if std::env::var("SURFOS_INSTALL_EXECUTE").ok().as_deref() != Some("1") {
            return Err(InstallError::Refused);
        }
        let target = step
            .args
            .iter()
            .find(|arg| self.targets.iter().any(|disk| disk == *arg));
        if step.writes && target.is_none() && step.program != "efibootmgr" {
            return Err(InstallError::NoTarget);
        }
        if let Some(disk) = target {
            if !is_whole_disk(disk) {
                return Err(InstallError::NotWholeDisk);
            }
        }
        let mut command = std::process::Command::new(&step.program);
        command.args(&step.args);
        let status = command.status().map_err(|_| InstallError::Io)?;
        if status.success() {
            Ok(())
        } else {
            Err(InstallError::Io)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmToken {
    pub phrase: String,
    pub targets: Vec<String>,
    pub serials: Vec<String>,
    pub dry_run: bool,
}

pub fn issue_token(auth: &WipeAuthorization) -> Result<ConfirmToken, InstallError> {
    if !auth.confirmed() {
        return Err(InstallError::ConfirmationRequired);
    }
    if auth.dry_run() {
        return Err(InstallError::Refused);
    }
    Ok(ConfirmToken {
        phrase: ERASE_PHRASE.into(),
        targets: auth.targets().to_vec(),
        serials: auth.serials().to_vec(),
        dry_run: false,
    })
}

pub fn token_matches(token: &ConfirmToken, live_serials: &[String]) -> Result<(), InstallError> {
    if token.phrase != ERASE_PHRASE || token.dry_run {
        return Err(InstallError::ConfirmationRequired);
    }
    if token.serials.is_empty() || token.targets.is_empty() {
        return Err(InstallError::NoTarget);
    }
    for serial in &token.serials {
        if !live_serials.iter().any(|live| live == serial) {
            return Err(InstallError::SerialMismatch);
        }
    }
    Ok(())
}

pub fn foreign_efi_numbers(efibootmgr: &str) -> Vec<u16> {
    efibootmgr
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("Boot")?;
            let (number, desc) = rest.split_once(|ch: char| !ch.is_ascii_hexdigit())?;
            if number.len() != 4 {
                return None;
            }
            let lower = desc.to_ascii_lowercase();
            let foreign = lower.contains("windows boot manager")
                || lower.contains("microsoft")
                || lower.contains("\\efi\\microsoft\\");
            if !foreign {
                return None;
            }
            u16::from_str_radix(number, 16).ok()
        })
        .collect()
}

pub fn efi_removal_plan(efibootmgr: &str) -> Vec<DiskStep> {
    foreign_efi_numbers(efibootmgr)
        .into_iter()
        .map(|number| DiskStep {
            program: "efibootmgr".into(),
            args: vec!["-b".into(), format!("{number:04X}"), "-B".into()],
            writes: true,
        })
        .collect()
}

pub fn target_holds_root(mounts: &str, target: &str) -> bool {
    let root_sources: Vec<&str> = mounts
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let source = parts.next()?;
            let point = parts.next()?;
            if point == "/" {
                Some(source)
            } else {
                None
            }
        })
        .collect();
    root_sources.iter().any(|source| {
        *source == target
            || source
                .strip_prefix(target)
                .is_some_and(|rest| rest.starts_with(|ch: char| ch.is_ascii_digit() || ch == 'p'))
    })
}

pub fn reboot_allowed(auth: &WipeAuthorization) -> Result<(), InstallError> {
    if auth.confirmed() && !auth.dry_run() {
        Ok(())
    } else {
        Err(InstallError::Refused)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlKind {
    Label,
    Warning,
    Input,
    Button,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Control {
    pub id: &'static str,
    pub kind: ControlKind,
    pub enabled: bool,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupChoice {
    Undecided,
    Skip,
    Copy { destination: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub mode: Mode,
    pub machine: Option<machine::Machine>,
    pub image_verified: bool,
    pub backup: BackupChoice,
    pub bitlocker_volumes: Vec<machine::VolumeLock>,
    pub bitlocker_acked: bool,
    pub targets: Vec<String>,
    pub serials: Vec<String>,
    pub phrase: String,
    pub cancelled: bool,
}

impl Session {
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            machine: None,
            image_verified: false,
            backup: BackupChoice::Undecided,
            bitlocker_volumes: Vec::new(),
            bitlocker_acked: false,
            targets: Vec::new(),
            serials: Vec::new(),
            phrase: String::new(),
            cancelled: false,
        }
    }

    pub fn cancel(&mut self) {
        self.cancelled = true;
        self.phrase.clear();
    }

    pub fn skip_backup(&mut self) {
        self.backup = BackupChoice::Skip;
    }

    pub fn choose_backup(&mut self, destination: String) -> Result<(), InstallError> {
        let machine = self.machine.as_ref().ok_or(InstallError::Incompatible)?;
        let external = machine
            .external
            .iter()
            .any(|disk| disk.id == destination && disk.removable);
        if !external {
            return Err(InstallError::BackupDestination);
        }
        self.backup = BackupChoice::Copy { destination };
        Ok(())
    }

    pub fn ack_bitlocker(&mut self) {
        self.bitlocker_acked = true;
    }

    pub fn needs_bitlocker_ack(&self) -> bool {
        machine::protection_is_on(&self.bitlocker_volumes)
    }

    pub fn ready(&self) -> bool {
        if self.cancelled || !self.image_verified {
            return false;
        }
        let Some(machine) = &self.machine else {
            return false;
        };
        if !machine::compatibility(machine).compatible {
            return false;
        }
        if matches!(self.backup, BackupChoice::Undecided) {
            return false;
        }
        if self.needs_bitlocker_ack() && !self.bitlocker_acked {
            return false;
        }
        if self.targets.is_empty() || self.serials.len() != self.targets.len() {
            return false;
        }
        self.targets.iter().all(|disk| is_whole_disk(disk))
    }

    pub fn authorize(&self) -> Result<WipeAuthorization, InstallError> {
        if self.cancelled {
            return Err(InstallError::Cancelled);
        }
        if !self.ready() {
            if !self.image_verified {
                return Err(InstallError::Image);
            }
            if matches!(self.backup, BackupChoice::Undecided) {
                return Err(InstallError::BackupUndecided);
            }
            if self.needs_bitlocker_ack() && !self.bitlocker_acked {
                return Err(InstallError::BitLocker);
            }
            return Err(InstallError::Incompatible);
        }
        authorize_wipe(&self.phrase, &self.targets, &self.serials, self.mode)
    }
}

pub fn warning_view(session: &Session) -> Vec<Control> {
    let phrase_ok = session.phrase.trim() == ERASE_PHRASE;
    let confirm_enabled = session.ready() && phrase_ok;
    let confirm_label = if session.mode.writes() {
        "Erase the drive and stage the installer"
    } else {
        "Run the dry-run"
    };
    vec![
        Control {
            id: "title",
            kind: ControlKind::Label,
            enabled: true,
            text: PRODUCT.into(),
        },
        Control {
            id: "warning",
            kind: ControlKind::Warning,
            enabled: true,
            text: ERASE_WARNING.into(),
        },
        Control {
            id: "mode",
            kind: ControlKind::Label,
            enabled: true,
            text: if session.mode.writes() {
                "Execute mode is on. The drive is written only after ERASE.".into()
            } else {
                "Dry-run is on. This pass will not write the disk.".into()
            },
        },
        Control {
            id: "phrase",
            kind: ControlKind::Input,
            enabled: !session.cancelled,
            text: "Type ERASE".into(),
        },
        Control {
            id: "confirm",
            kind: ControlKind::Button,
            enabled: confirm_enabled,
            text: confirm_label.into(),
        },
        Control {
            id: "cancel",
            kind: ControlKind::Button,
            enabled: true,
            text: "Cancel".into(),
        },
    ]
}

pub fn plan_contains_secret(plan: &[DiskStep], secret: &str) -> bool {
    if secret.is_empty() {
        return false;
    }
    plan.iter().any(|step| {
        step.program.contains(secret) || step.args.iter().any(|arg| arg.contains(secret))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use machine::{Disk, Machine, VolumeLock, VolumeState};

    fn disk(id: &str, serial: &str) -> (String, String) {
        (id.into(), serial.into())
    }

    fn ready_session(mode: Mode) -> Session {
        let (target, serial) = disk("TEST-DISK-1", "SERIAL-1");
        let mut session = Session::new(mode);
        session.machine = Some(Machine {
            uefi: true,
            bits: 64,
            ram_bytes: 8 << 30,
            secure_boot: Some(true),
            disks: vec![Disk {
                id: target.clone(),
                serial: serial.clone(),
                size_bytes: 64 << 30,
                removable: false,
            }],
            external: vec![Disk {
                id: "TEST-DISK-USB".into(),
                serial: "USB".into(),
                size_bytes: 32 << 30,
                removable: true,
            }],
        });
        session.image_verified = true;
        session.skip_backup();
        session.targets = vec![target];
        session.serials = vec![serial];
        session.bitlocker_volumes = vec![VolumeLock {
            drive: "C:".into(),
            state: VolumeState::On,
        }];
        session
    }

    #[test]
    fn wipe_without_erase_does_not_touch_the_disk() {
        let mut bomb = BombDisk;
        let error = authorize_wipe(
            "erase",
            &["TEST-DISK-1".into()],
            &["SERIAL-1".into()],
            Mode::Execute,
        );
        assert_eq!(error, Err(InstallError::ConfirmationRequired));
        assert_eq!(
            authorize_wipe(
                "",
                &["TEST-DISK-1".into()],
                &["SERIAL-1".into()],
                Mode::Execute
            ),
            Err(InstallError::ConfirmationRequired)
        );
        let mut session = ready_session(Mode::Execute);
        session.ack_bitlocker();
        assert!(session.authorize().is_err());
        session.phrase = "erase".into();
        assert_eq!(
            session
                .authorize()
                .and_then(|auth| apply_wipe(&auth, &mut bomb)),
            Err(InstallError::ConfirmationRequired)
        );
    }

    #[test]
    fn dry_run_with_erase_never_writes() {
        let mut session = ready_session(Mode::DryRun);
        session.ack_bitlocker();
        session.phrase = ERASE_PHRASE.into();
        let auth = session.authorize().unwrap();
        assert!(auth.dry_run());
        let mut bomb = BombDisk;
        let report = apply_wipe(&auth, &mut bomb).unwrap();
        assert!(report.dry_run);
        assert!(!report.written);
        assert!(report.plan.iter().any(|step| step.program == "wipefs"));
        assert!(report.plan.iter().any(|step| step
            .args
            .windows(2)
            .any(|pair| { pair[0] == "--type" && pair[1] == "luks2" })));
        assert!(!plan_contains_secret(
            &report.plan,
            "super-secret-passphrase"
        ));
        assert_eq!(issue_token(&auth), Err(InstallError::Refused));
        assert_eq!(reboot_allowed(&auth), Err(InstallError::Refused));
        assert!(LiveDisk::open(&auth).is_err());
    }

    #[test]
    fn execute_mode_records_writes_only_after_erase() {
        let mut session = ready_session(Mode::Execute);
        session.ack_bitlocker();
        session.phrase = ERASE_PHRASE.into();
        let auth = session.authorize().unwrap();
        let mut recorder = RecordingDisk::default();
        let report = apply_wipe(&auth, &mut recorder).unwrap();
        assert!(report.written);
        assert_eq!(recorder.applied.len(), report.plan.len());
        assert!(recorder.applied.iter().any(|step| step.writes));
        let token = issue_token(&auth).unwrap();
        assert!(token_matches(&token, &["SERIAL-1".into()]).is_ok());
        assert_eq!(
            token_matches(&token, &["OTHER".into()]),
            Err(InstallError::SerialMismatch)
        );
        assert!(reboot_allowed(&auth).is_ok());
        assert!(LiveDisk::open(&auth).is_ok());
    }

    #[test]
    fn default_mode_is_dry_run_and_cancel_clears_the_phrase() {
        assert_eq!(Mode::from_execute_flag(false), Mode::DryRun);
        assert!(!Mode::DryRun.writes());
        let mut session = ready_session(Mode::Execute);
        session.ack_bitlocker();
        session.phrase = ERASE_PHRASE.into();
        session.cancel();
        assert_eq!(session.authorize(), Err(InstallError::Cancelled));
        assert!(session.phrase.is_empty());
    }

    #[test]
    fn confirm_button_stays_disabled_until_the_phrase_is_exact() {
        let mut session = ready_session(Mode::Execute);
        let view = warning_view(&session);
        let confirm = view.iter().find(|control| control.id == "confirm").unwrap();
        let cancel = view.iter().find(|control| control.id == "cancel").unwrap();
        assert!(!confirm.enabled);
        assert!(cancel.enabled);
        assert_eq!(
            view.iter()
                .filter(|control| control.id == "confirm")
                .count(),
            1
        );
        session.ack_bitlocker();
        session.phrase = "ERASE ".into();
        assert!(
            warning_view(&session)
                .iter()
                .find(|control| control.id == "confirm")
                .unwrap()
                .enabled
        );
        session.phrase = "PLEASE".into();
        assert!(
            !warning_view(&session)
                .iter()
                .find(|control| control.id == "confirm")
                .unwrap()
                .enabled
        );
    }

    #[test]
    fn partitions_and_foreign_boot_entries() {
        assert!(is_whole_disk("/dev/sda"));
        assert!(is_whole_disk("/dev/nvme0n1"));
        assert!(is_whole_disk("\\\\.\\PhysicalDrive0"));
        assert!(!is_whole_disk("/dev/sda1"));
        assert!(!is_whole_disk("/dev/nvme0n1p1"));
        assert!(!is_whole_disk("/dev/sda/../../etc/passwd"));
        let sample = "\
Boot0001* Windows Boot Manager\tHD(1)/File(\\EFI\\Microsoft\\Boot\\bootmgfw.efi)\n\
Boot0002* SurfOS\tHD(1)/File(\\EFI\\surfos\\boot.efi)\n";
        assert_eq!(foreign_efi_numbers(sample), vec![1]);
        assert!(target_holds_root("/dev/sda2 / ext4 ro 0 0\n", "/dev/sda"));
        assert!(!target_holds_root("/dev/sdb1 / ext4 ro 0 0\n", "/dev/sda"));
    }

    #[test]
    fn bitlocker_and_backup_are_required_before_confirmation() {
        let mut session = ready_session(Mode::DryRun);
        assert_eq!(session.authorize(), Err(InstallError::BitLocker));
        session.ack_bitlocker();
        session.backup = BackupChoice::Undecided;
        assert_eq!(session.authorize(), Err(InstallError::BackupUndecided));
        assert!(session.choose_backup("/dev/sda".into()).is_err());
        session.choose_backup("TEST-DISK-USB".into()).unwrap();
        session.phrase = ERASE_PHRASE.into();
        assert!(session.authorize().unwrap().dry_run());
    }
}
