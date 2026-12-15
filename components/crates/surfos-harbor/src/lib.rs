// SPDX-License-Identifier: Apache-2.0
//! Harbor installs only catalog entries whose permissions pass a fixed policy
//! and whose bytes carry a trusted signature. It never emits a sandbox
//! override that grants the host filesystem.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde::Deserialize;
use surfos_common::attest::{self, AttestError};
use thiserror::Error;

const FILESYSTEM_OK: &[&str] = &[
    "xdg-desktop",
    "xdg-documents",
    "xdg-download",
    "xdg-music",
    "xdg-pictures",
    "xdg-public-share",
    "xdg-templates",
    "xdg-videos",
];
const DEVICE_OK: &[&str] = &["dri"];
const SOCKET_OK: &[&str] = &["cups", "fallback-x11", "pulseaudio", "wayland"];

#[derive(Debug, Error, PartialEq, Eq)]
pub enum HarborError {
    #[error("catalog signature was rejected")]
    Signature,
    #[error("catalog is not valid")]
    Catalog,
    #[error("app {0} is not in the catalog")]
    Missing(String),
    #[error("permissions for {0} are not allowed")]
    Policy(String),
    #[error("{0} has to be rebuilt with SurfOS branding before it can be installed")]
    Rebuild(String),
    #[error("{0} is part of the system image")]
    NotInstallable(String),
    #[error("{0} is not installed")]
    NotInstalled(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct App {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub kind: String,
    pub branding: String,
    pub flatpak_ref: String,
    pub upstream: String,
    pub default_format: String,
    pub formats: Vec<String>,
    pub filesystem: Vec<String>,
    pub device: Vec<String>,
    pub socket: Vec<String>,
    pub network: bool,
    pub installable: bool,
    #[serde(default)]
    pub system_bins: Vec<String>,
    #[serde(default)]
    pub flatpak_args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Catalog {
    pub version: u32,
    pub apps: Vec<App>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallPlan {
    Flatpak {
        install: Vec<String>,
        tighten: Vec<String>,
    },
    RebuildRequired {
        id: String,
    },
    System {
        id: String,
    },
}

pub fn review(app: &App) -> Result<(), HarborError> {
    if !app.id.starts_with("org.surfos.") || app.name.trim().is_empty() {
        return Err(HarborError::Policy(app.id.clone()));
    }
    if !app.formats.iter().any(|fmt| fmt == &app.default_format) {
        return Err(HarborError::Policy(app.id.clone()));
    }
    if !matches!(app.kind.as_str(), "flatpak" | "system") {
        return Err(HarborError::Policy(app.id.clone()));
    }
    if !matches!(app.branding.as_str(), "native" | "wrapper" | "rebuild") {
        return Err(HarborError::Policy(app.id.clone()));
    }
    for entry in app
        .filesystem
        .iter()
        .chain(app.device.iter())
        .chain(app.socket.iter())
    {
        if entry.contains("..") || entry.contains('/') || entry.contains(' ') {
            return Err(HarborError::Policy(app.id.clone()));
        }
    }
    for fs in &app.filesystem {
        if !FILESYSTEM_OK.contains(&fs.as_str()) {
            return Err(HarborError::Policy(app.id.clone()));
        }
    }
    for device in &app.device {
        if !DEVICE_OK.contains(&device.as_str()) {
            return Err(HarborError::Policy(app.id.clone()));
        }
    }
    for socket in &app.socket {
        if !SOCKET_OK.contains(&socket.as_str()) {
            return Err(HarborError::Policy(app.id.clone()));
        }
    }
    Ok(())
}

pub fn load_catalog(bytes: &[u8]) -> Result<Catalog, HarborError> {
    let catalog: Catalog = serde_json::from_slice(bytes).map_err(|_| HarborError::Catalog)?;
    if catalog.version != 1 {
        return Err(HarborError::Catalog);
    }
    let mut ids = BTreeSet::new();
    for app in &catalog.apps {
        if !ids.insert(app.id.clone()) {
            return Err(HarborError::Catalog);
        }
        review(app)?;
    }
    Ok(catalog)
}

pub fn verify_catalog(
    bytes: &[u8],
    signature_hex: &str,
    public_keys: &[[u8; 32]],
) -> Result<Catalog, HarborError> {
    let signature: [u8; 64] =
        attest::parse_hex_fixed(signature_hex).map_err(|_| HarborError::Signature)?;
    let ok = public_keys
        .iter()
        .any(|key| attest::verify(key, bytes, &signature).is_ok());
    if !ok {
        return Err(HarborError::Signature);
    }
    load_catalog(bytes)
}

pub fn plan_install(app: &App, allow_unrebranded: bool) -> Result<InstallPlan, HarborError> {
    review(app)?;
    if !app.installable || app.kind == "system" {
        return Ok(InstallPlan::System { id: app.id.clone() });
    }
    if app.branding == "rebuild" && !allow_unrebranded {
        return Ok(InstallPlan::RebuildRequired { id: app.id.clone() });
    }
    if app.flatpak_ref.is_empty() || app.flatpak_ref.contains(' ') {
        return Err(HarborError::Policy(app.id.clone()));
    }
    Ok(InstallPlan::Flatpak {
        install: vec![
            "flatpak".into(),
            "install".into(),
            "-y".into(),
            "--noninteractive".into(),
            "flathub".into(),
            app.flatpak_ref.clone(),
        ],
        tighten: override_args(app),
    })
}

pub fn override_args(app: &App) -> Vec<String> {
    let mut args = vec![
        "flatpak".into(),
        "override".into(),
        "--system".into(),
        "--nofilesystem=host".to_string(),
        "--nofilesystem=home".into(),
        "--nofilesystem=host-os".into(),
        "--nodevice=all".into(),
        "--nosocket=session-bus".into(),
        "--nosocket=system-bus".into(),
        "--nosocket=ssh-auth".into(),
        "--nosocket=gpg-agent".into(),
    ];
    for fs in &app.filesystem {
        args.push(format!("--filesystem={fs}"));
    }
    for device in &app.device {
        args.push(format!("--device={device}"));
    }
    for socket in &app.socket {
        args.push(format!("--socket={socket}"));
    }
    if app.network {
        args.push("--share=network".into());
    } else {
        args.push("--unshare=network".into());
    }
    args.push(app.flatpak_ref.clone());
    args
}

pub fn plan_launch(
    app: &App,
    existing_bins: &BTreeSet<String>,
    allow_unrebranded: bool,
    user_args: &[String],
) -> Result<Vec<String>, HarborError> {
    review(app)?;
    for bin in &app.system_bins {
        if existing_bins.contains(bin) {
            let mut argv = vec![bin.clone()];
            argv.extend(user_args.iter().cloned());
            return Ok(argv);
        }
    }
    if app.branding == "rebuild" && !allow_unrebranded {
        return Err(HarborError::Rebuild(app.id.clone()));
    }
    if app.kind == "flatpak" && !app.flatpak_ref.is_empty() {
        let mut argv = vec!["flatpak".into(), "run".into(), app.flatpak_ref.clone()];
        argv.extend(app.flatpak_args.iter().cloned());
        argv.extend(user_args.iter().cloned());
        return Ok(argv);
    }
    Err(HarborError::NotInstalled(app.id.clone()))
}

pub fn find_app<'a>(catalog: &'a Catalog, id: &str) -> Result<&'a App, HarborError> {
    catalog
        .apps
        .iter()
        .find(|app| {
            app.id == id
                || app.id.ends_with(&format!(".{id}"))
                || app.name.eq_ignore_ascii_case(id)
                || app.system_bins.iter().any(|bin| bin == id)
        })
        .ok_or_else(|| HarborError::Missing(id.to_string()))
}

pub fn load_public_keys(dir: &Path) -> Result<Vec<[u8; 32]>, HarborError> {
    let mut keys = Vec::new();
    let entries = fs::read_dir(dir).map_err(|_| HarborError::Signature)?;
    for entry in entries {
        let entry = entry.map_err(|_| HarborError::Signature)?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.ends_with(".pub") {
            continue;
        }
        let text = fs::read_to_string(entry.path()).map_err(|_| HarborError::Signature)?;
        if text.len() > 256 {
            return Err(HarborError::Signature);
        }
        let key = attest::parse_hex_fixed(&text).map_err(|err| match err {
            AttestError::Length
            | AttestError::Key
            | AttestError::Signature
            | AttestError::ZeroSeed => HarborError::Signature,
        })?;
        keys.push(key);
    }
    if keys.is_empty() {
        return Err(HarborError::Signature);
    }
    Ok(keys)
}

pub fn repo_catalog() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/catalog.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use surfos_common::attest::{self, TEST_SEED};

    #[test]
    fn shipped_catalog_passes_policy() {
        let bytes = fs::read(repo_catalog()).unwrap();
        let catalog = load_catalog(&bytes).unwrap();
        assert!(catalog.apps.len() >= 20);
        assert!(catalog.apps.iter().any(|app| app.name == "Quill"));
        assert!(catalog.apps.iter().any(|app| app.name == "SurfOS Browser"));
        for app in &catalog.apps {
            assert!(!app.filesystem.iter().any(|f| f == "host" || f == "home"));
        }
    }

    #[test]
    fn host_filesystem_is_rejected() {
        let mut app = sample();
        app.filesystem = vec!["host".into()];
        assert!(review(&app).is_err());
    }

    #[test]
    fn signature_and_override() {
        let bytes = fs::read(repo_catalog()).unwrap();
        let signature = attest::sign(&TEST_SEED, &bytes).unwrap();
        let public = attest::public_from_secret(&TEST_SEED);
        let catalog = verify_catalog(&bytes, &hex::encode(signature), &[public]).unwrap();
        let brine = find_app(&catalog, "Brine").unwrap();
        let plan = plan_install(brine, false).unwrap();
        match plan {
            InstallPlan::Flatpak { install, tighten } => {
                assert!(install.iter().any(|arg| arg == "org.gimp.GIMP"));
                assert!(tighten.iter().any(|arg| arg == "--nofilesystem=host"));
                assert!(!tighten.iter().any(|arg| arg == "--filesystem=host"));
            }
            other => panic!("unexpected {other:?}"),
        }
        let quill = find_app(&catalog, "Quill").unwrap();
        assert!(matches!(
            plan_install(quill, false).unwrap(),
            InstallPlan::RebuildRequired { .. }
        ));
    }

    #[test]
    fn rebuild_apps_do_not_fall_back_to_upstream() {
        let bytes = fs::read(repo_catalog()).unwrap();
        let catalog = load_catalog(&bytes).unwrap();
        let browser = find_app(&catalog, "surfos-browser").unwrap();
        let bins = BTreeSet::new();
        assert!(matches!(
            plan_launch(browser, &bins, false, &[]),
            Err(HarborError::Rebuild(_))
        ));
        let mut present = BTreeSet::new();
        present.insert("surfos-browser".into());
        let argv = plan_launch(
            browser,
            &present,
            false,
            &["https://example.invalid".into()],
        )
        .unwrap();
        assert_eq!(argv[0], "surfos-browser");
        assert!(!argv.iter().any(|arg| arg.contains("flatpak")));
    }

    fn sample() -> App {
        App {
            id: "org.surfos.Example".into(),
            name: "Example".into(),
            summary: "Example".into(),
            kind: "flatpak".into(),
            branding: "wrapper".into(),
            flatpak_ref: "org.example.App".into(),
            upstream: "Example".into(),
            default_format: "png".into(),
            formats: vec!["png".into()],
            filesystem: vec!["xdg-pictures".into()],
            device: vec!["dri".into()],
            socket: vec!["wayland".into()],
            network: false,
            installable: true,
            system_bins: vec![],
            flatpak_args: vec![],
        }
    }
}
