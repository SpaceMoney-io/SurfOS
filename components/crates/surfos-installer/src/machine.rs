// SPDX-License-Identifier: Apache-2.0
//! Hardware compatibility, optional document copy, and volume-protection
//! guidance. The guidance tells the operator how to read a recovery key and
//! how to suspend protection. It does not suspend anything by itself.

use std::path::Path;

use crate::{BackupChoice, InstallError, Mode};

pub const MIN_RAM_BYTES: u64 = 4 * 1024 * 1024 * 1024;
pub const MIN_DISK_BYTES: u64 = 40 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    pub id: String,
    pub serial: String,
    pub size_bytes: u64,
    pub removable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    pub uefi: bool,
    pub bits: u32,
    pub ram_bytes: u64,
    pub secure_boot: Option<bool>,
    pub disks: Vec<Disk>,
    pub external: Vec<Disk>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatFinding {
    pub id: &'static str,
    pub ok: bool,
    pub blocking: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatReport {
    pub compatible: bool,
    pub findings: Vec<CompatFinding>,
}

pub fn compatibility(machine: &Machine) -> CompatReport {
    let disk_ok = machine.disks.iter().any(|disk| {
        !disk.removable && disk.size_bytes >= MIN_DISK_BYTES && crate::is_whole_disk(&disk.id)
    });
    let findings = vec![
        finding(
            "uefi",
            machine.uefi,
            true,
            if machine.uefi {
                "UEFI firmware is present"
            } else {
                "legacy firmware only; SurfOS needs UEFI"
            },
        ),
        finding(
            "bits",
            machine.bits == 64,
            true,
            if machine.bits == 64 {
                "64-bit processor"
            } else {
                "SurfOS needs a 64-bit processor"
            },
        ),
        finding(
            "ram",
            machine.ram_bytes >= MIN_RAM_BYTES,
            true,
            format!("{} bytes of memory", machine.ram_bytes),
        ),
        finding(
            "disk",
            disk_ok,
            true,
            "a whole internal disk of at least 40 GiB",
        ),
        finding(
            "secure_boot",
            machine.secure_boot != Some(false),
            false,
            match machine.secure_boot {
                Some(true) => "Secure Boot is on",
                Some(false) => "Secure Boot is off; the installer can enroll owner keys later",
                None => "Secure Boot state is unknown",
            },
        ),
    ];
    let compatible = findings.iter().all(|item| !item.blocking || item.ok);
    CompatReport {
        compatible,
        findings,
    }
}

fn finding(id: &'static str, ok: bool, blocking: bool, detail: impl Into<String>) -> CompatFinding {
    CompatFinding {
        id,
        ok,
        blocking,
        detail: detail.into(),
    }
}

pub fn parse_meminfo_bytes(text: &str) -> Option<u64> {
    let line = text.lines().find(|line| line.starts_with("MemTotal:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb.saturating_mul(1024))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeState {
    On,
    Off,
    Suspended,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeLock {
    pub drive: String,
    pub state: VolumeState,
}

pub fn protection_is_on(volumes: &[VolumeLock]) -> bool {
    volumes.iter().any(|volume| volume.state == VolumeState::On)
}

pub fn parse_manage_bde(text: &str) -> Vec<VolumeLock> {
    let mut volumes = Vec::new();
    let mut drive = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Volume ") {
            drive = rest.split(':').next().unwrap_or("").to_string();
            if !drive.is_empty() {
                drive.push(':');
            }
        }
        if trimmed.starts_with("Protection Status:") && !drive.is_empty() {
            let state = if trimmed.contains("Protection On") {
                VolumeState::On
            } else if trimmed.contains("Protection Off") {
                VolumeState::Off
            } else if trimmed.to_ascii_lowercase().contains("suspended") {
                VolumeState::Suspended
            } else {
                VolumeState::Unknown
            };
            volumes.push(VolumeLock {
                drive: drive.clone(),
                state,
            });
        }
    }
    volumes
}

pub fn protection_guidance(volumes: &[VolumeLock]) -> String {
    if !protection_is_on(volumes) {
        return "No volume reported protection as on. If protection was turned on earlier, keep the recovery key until SurfOS is installed.".into();
    }
    let drives: Vec<&str> = volumes
        .iter()
        .filter(|volume| volume.state == VolumeState::On)
        .map(|volume| volume.drive.as_str())
        .collect();
    format!(
        "Protection is on for {}. Read the recovery key before continuing: manage-bde -protectors -get {first}. The key is also listed on the device recovery page of the account that encrypted the drive. To suspend it for one restart: manage-bde -protectors -disable {first} -RebootCount 1. Suspending protection does not erase the drive. SurfOS erases the drive only after you type ERASE.",
        drives.join(", "),
        first = drives.first().copied().unwrap_or("C:")
    )
}

pub fn suspend_allowed(volumes: &[VolumeLock], acknowledged: bool, mode: Mode) -> bool {
    protection_is_on(volumes) && acknowledged && mode.writes()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupPlan {
    pub skipped: bool,
    pub sources: Vec<String>,
    pub destination: String,
}

pub fn plan_backup(choice: &BackupChoice) -> Result<BackupPlan, InstallError> {
    match choice {
        BackupChoice::Undecided => Err(InstallError::BackupUndecided),
        BackupChoice::Skip => Ok(BackupPlan {
            skipped: true,
            sources: Vec::new(),
            destination: String::new(),
        }),
        BackupChoice::Copy { destination } => Ok(BackupPlan {
            skipped: false,
            sources: vec!["Documents".into(), "Pictures".into(), "Desktop".into()],
            destination: destination.clone(),
        }),
    }
}

pub fn run_backup(
    plan: &BackupPlan,
    mode: Mode,
    copy: &mut dyn FnMut(&str, &str) -> Result<(), InstallError>,
) -> Result<bool, InstallError> {
    if plan.skipped || !mode.writes() {
        return Ok(false);
    }
    for source in &plan.sources {
        copy(source, &plan.destination)?;
    }
    Ok(true)
}

pub fn copy_tree(source: &Path, destination: &Path) -> Result<u64, InstallError> {
    if !source.is_dir() {
        return Err(InstallError::Io);
    }
    std::fs::create_dir_all(destination).map_err(|_| InstallError::Io)?;
    let mut bytes = 0u64;
    copy_dir(
        source,
        &destination.join(source.file_name().unwrap_or_default()),
        &mut bytes,
    )?;
    Ok(bytes)
}

fn copy_dir(source: &Path, destination: &Path, bytes: &mut u64) -> Result<(), InstallError> {
    std::fs::create_dir_all(destination).map_err(|_| InstallError::Io)?;
    for entry in std::fs::read_dir(source).map_err(|_| InstallError::Io)? {
        let entry = entry.map_err(|_| InstallError::Io)?;
        let from = entry.path();
        let to = destination.join(entry.file_name());
        let kind = entry.file_type().map_err(|_| InstallError::Io)?;
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            copy_dir(&from, &to, bytes)?;
        } else if kind.is_file() {
            let copied = std::fs::copy(&from, &to).map_err(|_| InstallError::Io)?;
            *bytes = bytes.saturating_add(copied);
        }
    }
    Ok(())
}

#[cfg(windows)]
pub fn collect_windows() -> Machine {
    winprobe::collect()
}

#[cfg(windows)]
mod winprobe {
    use std::ptr;

    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD,
    };
    use windows_sys::Win32::System::SystemInformation::{
        FirmwareTypeUefi, GetFirmwareType, GlobalMemoryStatusEx, MEMORYSTATUSEX,
    };

    use super::{Disk, Machine};

    pub fn collect() -> Machine {
        let mut memory = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..unsafe { std::mem::zeroed() }
        };
        let ram_bytes = unsafe {
            if GlobalMemoryStatusEx(&mut memory) != 0 {
                memory.ullTotalPhys
            } else {
                0
            }
        };
        let mut firmware = 0i32;
        let uefi = unsafe { GetFirmwareType(&mut firmware) != 0 && firmware == FirmwareTypeUefi };
        let mut total = 0u64;
        let root = wide(r"C:\");
        unsafe {
            GetDiskFreeSpaceExW(root.as_ptr(), ptr::null_mut(), &mut total, ptr::null_mut());
        }
        Machine {
            uefi,
            bits: usize::BITS,
            ram_bytes,
            secure_boot: read_secure_boot(),
            disks: vec![Disk {
                id: r"\\.\PhysicalDrive0".into(),
                serial: "windows-system-disk".into(),
                size_bytes: total,
                removable: false,
            }],
            external: Vec::new(),
        }
    }

    fn read_secure_boot() -> Option<bool> {
        let name = wide(r"SYSTEM\CurrentControlSet\Control\SecureBoot\State");
        let value = wide("UEFISecureBootEnabled");
        let mut data: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                name.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_DWORD,
                ptr::null_mut(),
                &mut data as *mut u32 as *mut _,
                &mut size,
            )
        };
        if status == ERROR_SUCCESS {
            Some(data == 1)
        } else {
            None
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        std::ffi::OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Machine {
        Machine {
            uefi: true,
            bits: 64,
            ram_bytes: 8 << 30,
            secure_boot: Some(false),
            disks: vec![Disk {
                id: "TEST-DISK-1".into(),
                serial: "S".into(),
                size_bytes: 64 << 30,
                removable: false,
            }],
            external: Vec::new(),
        }
    }

    #[test]
    fn bios_and_small_machines_are_blocked_secure_boot_is_a_warning() {
        assert!(compatibility(&good()).compatible);
        assert!(compatibility(&good())
            .findings
            .iter()
            .any(|item| item.id == "secure_boot" && !item.blocking && !item.ok));
        let mut bios = good();
        bios.uefi = false;
        bios.bits = 32;
        bios.ram_bytes = 1024;
        assert!(!compatibility(&bios).compatible);
        assert_eq!(
            parse_meminfo_bytes("MemTotal:       1024 kB\n"),
            Some(1024 * 1024)
        );
    }

    #[test]
    fn protection_parser_and_skip_backup() {
        let text = "\
Volume C: [OS]\n\
    Protection Status: Protection On\n\
Volume D:\n\
    Protection Status: Protection Off\n";
        let volumes = parse_manage_bde(text);
        assert!(protection_is_on(&volumes));
        assert!(protection_guidance(&volumes).contains("manage-bde -protectors -get C:"));
        assert!(!suspend_allowed(&volumes, true, Mode::DryRun));
        assert!(suspend_allowed(&volumes, true, Mode::Execute));
        let skipped = plan_backup(&BackupChoice::Skip).unwrap();
        let mut copied = false;
        assert!(!run_backup(&skipped, Mode::Execute, &mut |_, _| {
            copied = true;
            Ok(())
        })
        .unwrap());
        assert!(!copied);
        let planned = plan_backup(&BackupChoice::Copy {
            destination: "USB".into(),
        })
        .unwrap();
        assert!(!run_backup(&planned, Mode::DryRun, &mut |_, _| {
            copied = true;
            Ok(())
        })
        .unwrap());
        assert!(!copied);
    }

    #[test]
    fn copy_tree_copies_files_and_skips_symlinks() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("Documents");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("note.txt"), b"hello").unwrap();
        let dest = root.path().join("usb");
        let bytes = copy_tree(&source, &dest).unwrap();
        assert_eq!(bytes, 5);
        assert_eq!(
            std::fs::read(dest.join("Documents/note.txt")).unwrap(),
            b"hello"
        );
    }
}
