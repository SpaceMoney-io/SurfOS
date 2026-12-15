// SPDX-License-Identifier: Apache-2.0
//! Staging runs only after a confirmed execute authorization. Dry-run returns
//! the same plan and does not call the writer. The wipe itself happens in the
//! installer environment after reboot, and only when the token matches.

use crate::{InstallError, WipeAuthorization};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StageRequest {
    BootEntry { image: String },
    Usb { device: String, image: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageStep {
    pub action: String,
    pub target: String,
    pub writes: bool,
}

pub fn stage_plan(
    request: &StageRequest,
    wipe_targets: &[String],
) -> Result<Vec<StageStep>, InstallError> {
    match request {
        StageRequest::BootEntry { image } => {
            if image.trim().is_empty() {
                return Err(InstallError::Image);
            }
            Ok(vec![StageStep {
                action: "create-boot-entry".into(),
                target: image.clone(),
                writes: true,
            }])
        }
        StageRequest::Usb { device, image } => {
            if !crate::is_whole_disk(device) {
                return Err(InstallError::NotWholeDisk);
            }
            if wipe_targets.iter().any(|target| target == device) {
                return Err(InstallError::TargetIsRoot);
            }
            if image.trim().is_empty() {
                return Err(InstallError::Image);
            }
            Ok(vec![StageStep {
                action: "write-usb".into(),
                target: device.clone(),
                writes: true,
            }])
        }
    }
}

pub trait StageOps {
    fn apply(&mut self, step: &StageStep) -> Result<(), InstallError>;
}

#[derive(Debug, Default)]
pub struct BombStage;

impl StageOps for BombStage {
    fn apply(&mut self, step: &StageStep) -> Result<(), InstallError> {
        panic!("stage write without execute authorization: {}", step.action);
    }
}

#[derive(Debug, Default)]
pub struct RecordingStage {
    pub applied: Vec<StageStep>,
}

impl StageOps for RecordingStage {
    fn apply(&mut self, step: &StageStep) -> Result<(), InstallError> {
        self.applied.push(step.clone());
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageReport {
    pub dry_run: bool,
    pub written: bool,
    pub plan: Vec<StageStep>,
}

pub fn write_usb_image(device: &str, image: &std::path::Path) -> Result<(), InstallError> {
    if std::env::var("SURFOS_INSTALL_EXECUTE").ok().as_deref() != Some("1") {
        return Err(InstallError::Refused);
    }
    if !crate::is_whole_disk(device) || !image.is_file() {
        return Err(InstallError::NotWholeDisk);
    }
    let status = std::process::Command::new("dd")
        .arg(format!("if={}", image.display()))
        .arg(format!("of={device}"))
        .args(["bs=4M", "conv=fsync", "status=none"])
        .status()
        .map_err(|_| InstallError::Io)?;
    if status.success() {
        Ok(())
    } else {
        Err(InstallError::Io)
    }
}

pub fn apply_stage(
    auth: &WipeAuthorization,
    request: &StageRequest,
    ops: &mut dyn StageOps,
) -> Result<StageReport, InstallError> {
    if !auth.confirmed() {
        return Err(InstallError::ConfirmationRequired);
    }
    let plan = stage_plan(request, auth.targets())?;
    if auth.dry_run() {
        return Ok(StageReport {
            dry_run: true,
            written: false,
            plan,
        });
    }
    for step in &plan {
        ops.apply(step)?;
    }
    Ok(StageReport {
        dry_run: false,
        written: true,
        plan,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{authorize_wipe, Mode};

    fn auth(mode: Mode) -> WipeAuthorization {
        authorize_wipe("ERASE", &["TEST-DISK-1".into()], &["SERIAL-1".into()], mode).unwrap()
    }

    #[test]
    fn dry_run_does_not_stage_and_usb_cannot_be_the_wipe_target() {
        let request = StageRequest::Usb {
            device: "TEST-DISK-USB".into(),
            image: "surfos.iso".into(),
        };
        let mut bomb = BombStage;
        let report = apply_stage(&auth(Mode::DryRun), &request, &mut bomb).unwrap();
        assert!(report.dry_run && !report.written);
        let same = StageRequest::Usb {
            device: "TEST-DISK-1".into(),
            image: "surfos.iso".into(),
        };
        assert_eq!(
            stage_plan(&same, &["TEST-DISK-1".into()]),
            Err(InstallError::TargetIsRoot)
        );
        let mut recorder = RecordingStage::default();
        let written = apply_stage(&auth(Mode::Execute), &request, &mut recorder).unwrap();
        assert!(written.written);
        assert_eq!(recorder.applied.len(), 1);
    }
}
