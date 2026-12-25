// SPDX-License-Identifier: Apache-2.0
//! SurfOS Browser launcher plans and policy checks.
//!
//! The engine is a Gecko fork of Firefox ESR. This crate does not compile
//! that engine. It checks the overlay that does, and it plans the sandbox
//! the launcher will use.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use thiserror::Error;

pub const ENGINE_PATH: &str = "/usr/lib/surfos/browser/lib/surfos-browser";
pub const UBLOCK_PATH: &str = "/usr/lib/surfos/browser/extensions/uBlock0@raymondhill.net.xpi";
pub const FALLBACK_PATHS: &[&str] = &[
    "/usr/bin/firefox-esr",
    "/usr/lib64/firefox-esr/firefox",
    "/usr/lib64/firefox-esr/firefox-esr",
    "/usr/bin/firefox",
    "/usr/lib64/firefox/firefox",
];
pub const START_PAGE: &str = "file:///usr/share/surfos/browser/source/start.html";
pub const BROWSER_LIMIT: &str = "\
No browser is perfectly safe. A page can still attack the engine, and a sandbox escape can reach the user. \
Disposable windows drop that window's profile when they close. They do not make a risky page safe. \
Safe Browsing contacts its provider. A clean download stays untrusted. \
The engine is Gecko from Firefox ESR, rebuilt without upstream trademarks. Security fixes arrive only when Tide ships a new image.";

const STYLES: &[&str] = &["crest", "drift", "keel", "lumen", "nightwave"];
const DOH_URL: &str = "https://dns.quad9.net/dns-query";
const VAULT_URL: &str = "http://127.0.0.1:8080/";
const UBLOCK_ID: &str = "uBlock0@raymondhill.net";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LaunchError {
    #[error("launch request is not allowed")]
    Denied,
    #[error("io error")]
    Io,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EsrLock {
    pub version: String,
    pub source_dir: String,
    pub archive: String,
    pub sha256: String,
    pub ublock_version: String,
    pub ublock_url: String,
    pub ublock_sha256: String,
    pub recorded: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserState {
    pub policies_locked: bool,
    pub confined: bool,
    pub engine_present: bool,
    pub fallback_present: bool,
    pub ublock_pinned: bool,
    pub ublock_installed: bool,
    pub themes_ready: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserRow {
    pub id: &'static str,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserCard {
    pub rows: Vec<BrowserRow>,
    pub limit: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlan {
    pub disposable: bool,
    pub engine: PathBuf,
    pub session_dir: PathBuf,
    pub downloads: Option<PathBuf>,
    pub ro_binds: Vec<(PathBuf, PathBuf)>,
    pub sockets: Vec<(PathBuf, PathBuf)>,
    pub dri: bool,
    pub urls: Vec<String>,
}

pub fn repo_browser() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../browser")
}

pub fn parse_lock(text: &str) -> Result<EsrLock, LaunchError> {
    let mut values = std::collections::BTreeMap::<String, String>::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(LaunchError::Denied);
        };
        let value = value.trim().trim_matches('"').trim();
        if key.trim().is_empty() || value.is_empty() || value.contains('\n') {
            return Err(LaunchError::Denied);
        }
        values.insert(key.trim().to_string(), value.to_string());
    }
    let lock = EsrLock {
        version: values.get("version").cloned().ok_or(LaunchError::Denied)?,
        source_dir: values
            .get("source_dir")
            .cloned()
            .ok_or(LaunchError::Denied)?,
        archive: values.get("archive").cloned().ok_or(LaunchError::Denied)?,
        sha256: values.get("sha256").cloned().ok_or(LaunchError::Denied)?,
        ublock_version: values
            .get("ublock_version")
            .cloned()
            .ok_or(LaunchError::Denied)?,
        ublock_url: values
            .get("ublock_url")
            .cloned()
            .ok_or(LaunchError::Denied)?,
        ublock_sha256: values
            .get("ublock_sha256")
            .cloned()
            .ok_or(LaunchError::Denied)?,
        recorded: values.get("recorded").cloned().ok_or(LaunchError::Denied)?,
    };
    if !lock.version.ends_with("esr")
        || !lock.archive.starts_with("https://")
        || lock.archive.contains(' ')
        || !lock.ublock_url.starts_with("https://")
        || !hex64(&lock.sha256)
        || !hex64(&lock.ublock_sha256)
        || lock.source_dir.contains('/')
        || lock.source_dir.contains("..")
    {
        return Err(LaunchError::Denied);
    }
    Ok(lock)
}

fn hex64(text: &str) -> bool {
    text.len() == 64 && text.chars().all(|ch| ch.is_ascii_hexdigit())
}

pub fn policies_locked(text: &str) -> bool {
    policy_failures(text).is_empty()
}

pub fn policy_failures(text: &str) -> Vec<String> {
    let mut failures = Vec::new();
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        failures.push("policies are not json".into());
        return failures;
    };
    let Some(policies) = value.get("policies") else {
        failures.push("policies object missing".into());
        return failures;
    };
    require(
        policies.get("HTTPSOnlyMode").and_then(Value::as_str) == Some("force_enabled"),
        "https-only",
        &mut failures,
    );
    match policies.get("DNSOverHTTPS") {
        Some(doh) => {
            require(
                doh.get("Enabled") == Some(&Value::Bool(true)),
                "doh enabled",
                &mut failures,
            );
            require(
                doh.get("ProviderURL").and_then(Value::as_str) == Some(DOH_URL),
                "doh provider",
                &mut failures,
            );
            require(
                doh.get("Locked") == Some(&Value::Bool(false)),
                "doh unlocked",
                &mut failures,
            );
            require(
                doh.get("Fallback") == Some(&Value::Bool(true)),
                "doh fallback",
                &mut failures,
            );
        }
        None => failures.push("doh missing".into()),
    }
    for key in [
        "DisableTelemetry",
        "DisableFirefoxStudies",
        "DisablePocket",
        "DisableAppUpdate",
    ] {
        require(
            policies.get(key) == Some(&Value::Bool(true)),
            key,
            &mut failures,
        );
    }
    require(
        policies.get("PasswordManagerEnabled") == Some(&Value::Bool(false)),
        "passwords off",
        &mut failures,
    );
    require(
        policies.get("OfferToSaveLogins") == Some(&Value::Bool(false)),
        "offer passwords off",
        &mut failures,
    );
    match policies.get("EnableTrackingProtection") {
        Some(etp) => {
            require(
                etp.get("Locked") == Some(&Value::Bool(true)),
                "etp locked",
                &mut failures,
            );
            require(
                etp.get("Value") == Some(&Value::Bool(true)),
                "etp on",
                &mut failures,
            );
            require(
                etp.get("Fingerprinting") == Some(&Value::Bool(true)),
                "etp fingerprinting",
                &mut failures,
            );
            require(
                etp.get("Category").and_then(Value::as_str) == Some("strict"),
                "etp strict",
                &mut failures,
            );
        }
        None => failures.push("etp missing".into()),
    }
    match policies.get("Cookies") {
        Some(cookies) => {
            require(
                cookies.get("Behavior").and_then(Value::as_str) == Some("reject-foreign"),
                "third-party cookies",
                &mut failures,
            );
            require(
                cookies.get("Locked") == Some(&Value::Bool(true)),
                "cookie behavior locked",
                &mut failures,
            );
        }
        None => failures.push("cookies missing".into()),
    }
    match policies.get("SanitizeOnShutdown") {
        Some(sanitize) => {
            require(
                sanitize.get("Cookies") == Some(&Value::Bool(true)),
                "clear cookies",
                &mut failures,
            );
            require(
                sanitize.get("Locked") == Some(&Value::Bool(false)),
                "clear cookies togglable",
                &mut failures,
            );
        }
        None => failures.push("sanitize missing".into()),
    }
    match policies.get("FirefoxHome") {
        Some(home) => {
            require(
                home.get("SponsoredTopSites") == Some(&Value::Bool(false)),
                "sponsored topsites",
                &mut failures,
            );
            require(
                home.get("SponsoredPocket") == Some(&Value::Bool(false)),
                "sponsored pocket",
                &mut failures,
            );
            require(
                home.get("Pocket") == Some(&Value::Bool(false)),
                "pocket",
                &mut failures,
            );
            require(
                home.get("Locked") == Some(&Value::Bool(true)),
                "home locked",
                &mut failures,
            );
        }
        None => failures.push("home missing".into()),
    }
    match policies.get("FirefoxSuggest") {
        Some(suggest) => {
            require(
                suggest.get("SponsoredSuggestions") == Some(&Value::Bool(false)),
                "sponsored suggestions",
                &mut failures,
            );
            require(
                suggest.get("Locked") == Some(&Value::Bool(true)),
                "suggest locked",
                &mut failures,
            );
        }
        None => failures.push("suggest missing".into()),
    }
    match policies.get("DisableSecurityBypass") {
        Some(bypass) => {
            require(
                bypass.get("SafeBrowsing") == Some(&Value::Bool(true)),
                "safe browsing bypass blocked",
                &mut failures,
            );
        }
        None => failures.push("safe browsing policy missing".into()),
    }
    let install = policies
        .get("ExtensionSettings")
        .and_then(|ext| ext.get(UBLOCK_ID))
        .and_then(|entry| entry.get("installation_mode"))
        .and_then(Value::as_str);
    require(
        install == Some("force_installed"),
        "content blocker force installed",
        &mut failures,
    );
    let bookmarks = policies.get("Bookmarks").and_then(Value::as_array);
    let vault = bookmarks.is_some_and(|items| {
        items
            .iter()
            .any(|item| item.get("URL").and_then(Value::as_str) == Some(VAULT_URL))
    });
    require(vault, "vault bookmark", &mut failures);
    let Some(prefs) = policies.get("Preferences") else {
        failures.push("preferences missing".into());
        return failures;
    };
    locked_bool(
        prefs,
        "browser.safebrowsing.malware.enabled",
        true,
        &mut failures,
    );
    locked_bool(
        prefs,
        "browser.safebrowsing.phishing.enabled",
        true,
        &mut failures,
    );
    locked_bool(
        prefs,
        "privacy.fingerprintingProtection",
        true,
        &mut failures,
    );
    locked_bool(
        prefs,
        "privacy.trackingprotection.fingerprinting.enabled",
        true,
        &mut failures,
    );
    user_bool(prefs, "privacy.resistFingerprinting", false, &mut failures);
    locked_bool(
        prefs,
        "media.peerconnection.ice.default_address_only",
        true,
        &mut failures,
    );
    locked_bool(
        prefs,
        "media.peerconnection.ice.no_host",
        true,
        &mut failures,
    );
    locked_bool(prefs, "media.peerconnection.enabled", true, &mut failures);
    locked_i64(prefs, "security.sandbox.content.level", 4, &mut failures);
    locked_bool(prefs, "fission.autostart", true, &mut failures);
    locked_i64(prefs, "network.cookie.cookieBehavior", 1, &mut failures);
    default_bool(
        prefs,
        "privacy.sanitize.sanitizeOnShutdown",
        true,
        &mut failures,
    );
    default_bool(
        prefs,
        "privacy.clearOnShutdown.cookies",
        true,
        &mut failures,
    );
    default_i64(prefs, "network.cookie.lifetimePolicy", 2, &mut failures);
    locked_bool(prefs, "signon.rememberSignons", false, &mut failures);
    locked_bool(prefs, "extensions.pocket.enabled", false, &mut failures);
    locked_bool(
        prefs,
        "browser.newtabpage.activity-stream.showSponsored",
        false,
        &mut failures,
    );
    locked_bool(
        prefs,
        "datareporting.healthreport.uploadEnabled",
        false,
        &mut failures,
    );
    locked_bool(prefs, "toolkit.telemetry.enabled", false, &mut failures);
    locked_bool(
        prefs,
        "app.shield.optoutstudies.enabled",
        false,
        &mut failures,
    );
    locked_bool(prefs, "app.normandy.enabled", false, &mut failures);
    locked_bool(prefs, "app.update.enabled", false, &mut failures);
    locked_bool(prefs, "dom.security.https_only_mode", true, &mut failures);
    default_bool(
        prefs,
        "privacy.query_stripping.enabled",
        true,
        &mut failures,
    );
    default_i64(
        prefs,
        "network.http.referer.XOriginTrimmingPolicy",
        2,
        &mut failures,
    );
    locked_bool(prefs, "network.prefetch-next", false, &mut failures);
    default_bool(prefs, "beacon.enabled", false, &mut failures);
    locked_bool(
        prefs,
        "toolkit.legacyUserProfileCustomizations.stylesheets",
        true,
        &mut failures,
    );
    failures
}

fn require(ok: bool, what: &str, failures: &mut Vec<String>) {
    if !ok {
        failures.push(what.to_string());
    }
}

fn pref<'a>(prefs: &'a Value, key: &str) -> Option<&'a Value> {
    prefs.get(key)
}

fn locked_bool(prefs: &Value, key: &str, want: bool, failures: &mut Vec<String>) {
    let entry = pref(prefs, key);
    require(
        entry.and_then(|item| item.get("Value")) == Some(&Value::Bool(want))
            && entry
                .and_then(|item| item.get("Status"))
                .and_then(Value::as_str)
                == Some("locked"),
        key,
        failures,
    );
}

fn locked_i64(prefs: &Value, key: &str, want: i64, failures: &mut Vec<String>) {
    let entry = pref(prefs, key);
    require(
        entry
            .and_then(|item| item.get("Value"))
            .and_then(Value::as_i64)
            == Some(want)
            && entry
                .and_then(|item| item.get("Status"))
                .and_then(Value::as_str)
                == Some("locked"),
        key,
        failures,
    );
}

fn default_bool(prefs: &Value, key: &str, want: bool, failures: &mut Vec<String>) {
    let entry = pref(prefs, key);
    require(
        entry.and_then(|item| item.get("Value")) == Some(&Value::Bool(want))
            && entry
                .and_then(|item| item.get("Status"))
                .and_then(Value::as_str)
                == Some("default"),
        key,
        failures,
    );
}

fn default_i64(prefs: &Value, key: &str, want: i64, failures: &mut Vec<String>) {
    let entry = pref(prefs, key);
    require(
        entry
            .and_then(|item| item.get("Value"))
            .and_then(Value::as_i64)
            == Some(want)
            && entry
                .and_then(|item| item.get("Status"))
                .and_then(Value::as_str)
                == Some("default"),
        key,
        failures,
    );
}

fn user_bool(prefs: &Value, key: &str, want: bool, failures: &mut Vec<String>) {
    let entry = pref(prefs, key);
    require(
        entry.and_then(|item| item.get("Value")) == Some(&Value::Bool(want))
            && entry
                .and_then(|item| item.get("Status"))
                .and_then(Value::as_str)
                == Some("user"),
        key,
        failures,
    );
}

pub fn themes_ready(share: &Path) -> bool {
    STYLES.iter().all(|id| {
        share
            .join("themes")
            .join(id)
            .join("userChrome.css")
            .is_file()
    })
}

pub fn style_from_marker(text: &str) -> Option<&'static str> {
    let id = text.trim();
    STYLES.iter().copied().find(|style| *style == id)
}

pub fn style_from_colorscheme(text: &str) -> Option<&'static str> {
    for line in text.lines() {
        let Some(value) = line.trim().strip_prefix("ColorScheme=") else {
            continue;
        };
        return match value.trim() {
            "SurfOSCrest" => Some("crest"),
            "SurfOSDrift" => Some("drift"),
            "SurfOSKeel" => Some("keel"),
            "SurfOSLumen" => Some("lumen"),
            "SurfOSNightwave" => Some("nightwave"),
            _ => None,
        };
    }
    None
}

pub fn persistent_session(home: &Path) -> PathBuf {
    home.join(".local/share/surfos/browser/session")
}

pub fn sandbox_argv(plan: &LaunchPlan) -> Result<Vec<String>, LaunchError> {
    if plan.disposable && plan.downloads.is_some() {
        return Err(LaunchError::Denied);
    }
    if !plan.disposable && plan.downloads.is_none() {
        return Err(LaunchError::Denied);
    }
    if plan.session_dir.as_os_str().is_empty() || !plan.session_dir.is_absolute() {
        return Err(LaunchError::Denied);
    }
    if path_has_newline(&plan.engine) || path_has_newline(&plan.session_dir) {
        return Err(LaunchError::Denied);
    }
    for url in &plan.urls {
        if url.contains('\n') || url.starts_with('-') || url.contains('\0') {
            return Err(LaunchError::Denied);
        }
    }
    let mut argv = vec![
        "bwrap".into(),
        "--die-with-parent".into(),
        "--new-session".into(),
        "--unshare-pid".into(),
        "--unshare-uts".into(),
        "--unshare-ipc".into(),
        "--share-net".into(),
        "--proc".into(),
        "/proc".into(),
        "--dev".into(),
        "/dev".into(),
        "--tmpfs".into(),
        "/tmp".into(),
        "--tmpfs".into(),
        "/run".into(),
    ];
    // The tmpfs hides the host X11 socket. Bind it back so an X11 session can paint.
    if Path::new("/tmp/.X11-unix").exists() {
        argv.push("--ro-bind".into());
        argv.push("/tmp/.X11-unix".into());
        argv.push("/tmp/.X11-unix".into());
    }
    argv.extend([
        "--dir".into(),
        "/run/surfos-runtime".into(),
        "--ro-bind".into(),
        "/usr".into(),
        "/usr".into(),
        "--symlink".into(),
        "usr/bin".into(),
        "/bin".into(),
        "--symlink".into(),
        "usr/lib".into(),
        "/lib".into(),
        "--symlink".into(),
        "usr/lib64".into(),
        "/lib64".into(),
    ]);
    for (src, dest) in &plan.ro_binds {
        if path_has_newline(src) || path_has_newline(dest) {
            return Err(LaunchError::Denied);
        }
        argv.push("--ro-bind".into());
        argv.push(src.display().to_string());
        argv.push(dest.display().to_string());
    }
    for (src, dest) in &plan.sockets {
        if path_has_newline(src) || path_has_newline(dest) {
            return Err(LaunchError::Denied);
        }
        argv.push("--bind".into());
        argv.push(src.display().to_string());
        argv.push(dest.display().to_string());
    }
    if plan.dri {
        argv.extend(["--dev-bind".into(), "/dev/dri".into(), "/dev/dri".into()]);
    }
    argv.push("--bind".into());
    argv.push(plan.session_dir.display().to_string());
    argv.push("/home/surfos".into());
    if let Some(downloads) = &plan.downloads {
        if path_has_newline(downloads) || downloads.as_os_str().is_empty() {
            return Err(LaunchError::Denied);
        }
        argv.push("--bind".into());
        argv.push(downloads.display().to_string());
        argv.push("/home/surfos/Downloads".into());
    }
    argv.extend([
        "--setenv".into(),
        "HOME".into(),
        "/home/surfos".into(),
        "--setenv".into(),
        "XDG_RUNTIME_DIR".into(),
        "/run/surfos-runtime".into(),
        "--setenv".into(),
        "LIBGL_ALWAYS_SOFTWARE".into(),
        "1".into(),
        "--setenv".into(),
        "MOZ_CRASHREPORTER_DISABLE".into(),
        "1".into(),
    ]);
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        argv.push("--setenv".into());
        argv.push("MOZ_ENABLE_WAYLAND".into());
        argv.push("1".into());
    }
    argv.extend([
        "--chdir".into(),
        "/home/surfos".into(),
        "--".into(),
        plan.engine.display().to_string(),
        "-profile".into(),
        "/home/surfos/profile".into(),
    ]);
    if plan.disposable {
        argv.push("--no-remote".into());
        argv.push("--new-instance".into());
    }
    argv.extend(plan.urls.iter().cloned());
    if argv
        .iter()
        .any(|arg| arg.contains("MOZ_DISABLE_CONTENT_SANDBOX") || arg == "--unshare-user")
    {
        return Err(LaunchError::Denied);
    }
    Ok(argv)
}

fn path_has_newline(path: &Path) -> bool {
    path.display().to_string().contains('\n')
}

/// Native build wins. Otherwise the first existing distribution ESR binary is fallback.
pub fn resolve_engine(native: &Path, extras: &[PathBuf]) -> Option<(PathBuf, bool)> {
    if native.is_file() {
        return Some((native.to_path_buf(), false));
    }
    for path in extras {
        if path.is_file() {
            return Some((path.clone(), true));
        }
    }
    for candidate in FALLBACK_PATHS {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return Some((path, true));
        }
    }
    None
}

pub fn launch_urls(fallback: bool, notice: &str, urls: &[String]) -> Vec<String> {
    if !fallback {
        return urls.to_vec();
    }
    if urls.is_empty() {
        return vec![notice.to_string()];
    }
    if urls
        .iter()
        .any(|url| url.contains("start.html") || url.contains("fallback.html"))
    {
        return urls.to_vec();
    }
    let mut out = vec![notice.to_string()];
    out.extend(urls.iter().cloned());
    out
}

pub fn sign_bytes(secret: &[u8; 32], bytes: &[u8]) -> Result<String, LaunchError> {
    if secret == &surfos_common::attest::TEST_SEED || secret.iter().all(|byte| *byte == 0) {
        return Err(LaunchError::Denied);
    }
    let signature = surfos_common::attest::sign(secret, bytes).map_err(|_| LaunchError::Denied)?;
    Ok(hex_encode(&signature))
}

pub fn verify_bytes(
    public_hex: &str,
    bytes: &[u8],
    signature_hex: &str,
) -> Result<(), LaunchError> {
    let public: [u8; 32] =
        surfos_common::attest::parse_hex_fixed(public_hex).map_err(|_| LaunchError::Denied)?;
    let signature: [u8; 64] =
        surfos_common::attest::parse_hex_fixed(signature_hex).map_err(|_| LaunchError::Denied)?;
    surfos_common::attest::verify(&public, bytes, &signature).map_err(|_| LaunchError::Denied)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

pub fn prepare_session(session: &Path, css: &str, fallback: bool) -> Result<(), LaunchError> {
    let chrome = session.join("profile/chrome");
    fs::create_dir_all(&chrome).map_err(|_| LaunchError::Io)?;
    fs::create_dir_all(session.join("Downloads")).map_err(|_| LaunchError::Io)?;
    let _ = fallback;
    fs::write(chrome.join("userChrome.css"), css).map_err(|_| LaunchError::Io)?;
    fs::write(
        session.join("profile/user.js"),
        format!(
            "user_pref(\"toolkit.legacyUserProfileCustomizations.stylesheets\", true);\n\
user_pref(\"browser.startup.homepage\", \"{START_PAGE}\");\n\
user_pref(\"browser.startup.page\", 1);\n\
user_pref(\"browser.startup.homepage_override.mstone\", \"ignore\");\n\
user_pref(\"startup.homepage_welcome_url\", \"\");\n\
user_pref(\"startup.homepage_override_url\", \"\");\n\
user_pref(\"browser.aboutwelcome.enabled\", false);\n\
user_pref(\"browser.newtabpage.enabled\", false);\n\
user_pref(\"browser.shell.checkDefaultBrowser\", false);\n\
user_pref(\"termsofuse.bypassNotification\", true);\n\
user_pref(\"datareporting.policy.dataSubmissionPolicyBypassNotification\", true);\n\
user_pref(\"gfx.webrender.software\", true);\n\
user_pref(\"layers.acceleration.disabled\", true);\n"
        ),
    )
    .map_err(|_| LaunchError::Io)?;
    Ok(())
}

pub fn destroy_session(session: &Path) -> Result<(), LaunchError> {
    if session.as_os_str().is_empty() || session == Path::new("/") {
        return Err(LaunchError::Denied);
    }
    match fs::remove_dir_all(session) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(LaunchError::Io),
    }
}

pub fn state_from_paths(share: &Path, engine: &Path, bwrap: &Path, ublock: &Path) -> BrowserState {
    let policy = fs::read_to_string(share.join("policies/policies.json")).unwrap_or_default();
    let lock = fs::read_to_string(share.join("ESR.lock")).unwrap_or_default();
    let resolved = resolve_engine(engine, &[]);
    BrowserState {
        policies_locked: policies_locked(&policy),
        confined: bwrap.is_file(),
        engine_present: resolved.as_ref().is_some_and(|(_, fallback)| !*fallback),
        fallback_present: resolved.as_ref().is_some_and(|(_, fallback)| *fallback),
        ublock_pinned: parse_lock(&lock).is_ok(),
        ublock_installed: ublock.is_file(),
        themes_ready: themes_ready(share),
    }
}

pub fn browser_card(state: &BrowserState) -> BrowserCard {
    BrowserCard {
        limit: BROWSER_LIMIT,
        rows: vec![
            row(
                "policies",
                state.policies_locked,
                "locked enterprise policies",
            ),
            row(
                "confinement",
                state.confined,
                "bubblewrap sandbox, Downloads only",
            ),
            row(
                "content_sandbox",
                state.policies_locked,
                "content sandbox level 4",
            ),
            row(
                "content_blocker",
                state.ublock_pinned,
                "pinned content blocker",
            ),
            row(
                "blocker_file",
                state.ublock_installed,
                "content blocker package installed",
            ),
            row(
                "themes",
                state.themes_ready,
                "Wardrobe themes, including Nightwave",
            ),
            row(
                "engine",
                state.engine_present,
                "engine binary from the ESR overlay build",
            ),
            row(
                "fallback",
                state.fallback_present,
                "distribution ESR package, labeled fallback mode",
            ),
            row(
                "runnable",
                state.engine_present || state.fallback_present,
                "a browser binary is installed",
            ),
            row(
                "disposable",
                state.confined,
                "Disposable window deletes its profile on close",
            ),
        ],
    }
}

fn row(id: &'static str, ok: bool, detail: &str) -> BrowserRow {
    BrowserRow {
        id,
        ok,
        detail: detail.to_string(),
    }
}

pub fn posture_ok(state: &BrowserState) -> bool {
    state.policies_locked
        && state.confined
        && state.ublock_pinned
        && state.ublock_installed
        && state.themes_ready
        && (state.engine_present || state.fallback_present)
}

pub fn local_sidebar_only(manifest: &str, sidebar: &str, html: &str) -> Result<(), &'static str> {
    let parsed: Value = serde_json::from_str(manifest).map_err(|_| "manifest")?;
    if parsed.get("content_scripts").is_some() {
        return Err("content script");
    }
    let perms = parsed
        .get("permissions")
        .and_then(Value::as_array)
        .ok_or("permissions")?;
    for perm in perms {
        let text = perm.as_str().unwrap_or("");
        if text == "<all_urls>"
            || text == "tabs"
            || text == "webRequest"
            || text.contains("https://")
            || text.contains("<all_urls>")
        {
            return Err("permission");
        }
    }
    if sidebar.contains("tabs.")
        || sidebar.contains("https://")
        || sidebar.contains("fetch(")
        || sidebar.contains("browser.tabs")
    {
        return Err("sidebar");
    }
    if sidebar.matches("http://").count() != 1 || !sidebar.contains(VAULT_URL) {
        return Err("origin");
    }
    if html.contains("checked=") || html.contains(" checked") {
        return Err("enabled by default");
    }
    let csp = parsed
        .get("content_security_policy")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !csp.contains("connect-src 'none'") || !csp.contains("frame-src http://127.0.0.1:8080") {
        return Err("csp");
    }
    Ok(())
}

pub fn branding_is_independent(brand_ftl: &str, mozconfig: &str) -> Result<(), &'static str> {
    if !brand_ftl.contains("-brand-product-name = SurfOS Browser")
        || !brand_ftl.contains("-vendor-short-name = SurfOS")
    {
        return Err("name");
    }
    if brand_ftl.contains("-brand-product-name = Firefox")
        || brand_ftl.contains("-vendor-short-name = Mozilla")
    {
        return Err("trademark");
    }
    if mozconfig.contains("--enable-official-branding")
        || mozconfig.contains("browser/branding/official")
    {
        return Err("official branding");
    }
    for flag in [
        "--with-branding=browser/branding/surfos",
        "--with-app-name=surfos-browser",
        "--disable-crashreporter",
        "--disable-updater",
    ] {
        if !mozconfig.contains(flag) {
            return Err("mozconfig");
        }
    }
    if mozconfig.contains("MOZ_TELEMETRY_REPORTING=")
        || mozconfig.contains("--without-wasm-sandboxed-libraries")
    {
        return Err("mozconfig");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_policies_lock_and_branding_is_independent() {
        let root = repo_browser();
        let policies = fs::read_to_string(root.join("policies/policies.json")).unwrap();
        let failures = policy_failures(&policies);
        assert!(failures.is_empty(), "{failures:?}");
        let mirror = fs::read_to_string(root.join("../apps/rebrand/marlin/policies.json")).unwrap();
        assert_eq!(policies, mirror);
        let brand = fs::read_to_string(
            root.join("overlay/browser/branding/surfos/locales/en-US/brand.ftl"),
        )
        .unwrap();
        let mozconfig = fs::read_to_string(root.join("mozconfig")).unwrap();
        assert!(branding_is_independent(&brand, &mozconfig).is_ok());
        let manifest = fs::read_to_string(
            root.join("overlay/browser/extensions/surfos/extension/manifest.json"),
        )
        .unwrap();
        let sidebar =
            fs::read_to_string(root.join("overlay/browser/extensions/surfos/extension/sidebar.js"))
                .unwrap();
        let html = fs::read_to_string(
            root.join("overlay/browser/extensions/surfos/extension/sidebar.html"),
        )
        .unwrap();
        assert!(local_sidebar_only(&manifest, &sidebar, &html).is_ok());
        let night = fs::read_to_string(root.join("themes/nightwave/userChrome.css")).unwrap();
        assert!(night.contains("#00E5FF"));
        assert!(night.contains("#FF2E88"));
        assert!(night.contains("#000000"));
        assert!(themes_ready(&root));
        let lock = parse_lock(&fs::read_to_string(root.join("ESR.lock")).unwrap()).unwrap();
        assert!(lock.version.ends_with("esr"));
        assert_eq!(lock.sha256.len(), 64);
        let series = fs::read_to_string(root.join("patches/series")).unwrap();
        for line in series.lines().filter(|line| !line.trim().is_empty()) {
            assert!(root.join("patches").join(line.trim()).is_file());
        }
    }

    #[test]
    fn sandbox_hides_home_except_downloads_and_disposable_is_isolated() {
        let home = PathBuf::from("/home/surfer");
        let session = persistent_session(&home);
        let downloads = home.join("Downloads");
        let plan = LaunchPlan {
            disposable: false,
            engine: PathBuf::from(ENGINE_PATH),
            session_dir: session.clone(),
            downloads: Some(downloads.clone()),
            ro_binds: vec![(PathBuf::from("/etc/ssl"), PathBuf::from("/etc/ssl"))],
            sockets: vec![],
            dri: true,
            urls: vec!["https://example.invalid".into()],
        };
        let argv = sandbox_argv(&plan).unwrap();
        assert_eq!(argv[0], "bwrap");
        assert!(!argv.iter().any(|arg| arg == "--unshare-user"));
        assert!(!argv
            .iter()
            .any(|arg| arg.contains("MOZ_DISABLE_CONTENT_SANDBOX")));
        assert!(argv.iter().any(|arg| arg == "MOZ_CRASHREPORTER_DISABLE"));
        assert!(!argv.iter().any(|arg| arg == &home.display().to_string()));
        assert!(argv.iter().any(|arg| arg == downloads.to_str().unwrap()));
        let session_at = argv
            .iter()
            .position(|arg| arg == session.to_str().unwrap())
            .unwrap();
        let downloads_at = argv
            .iter()
            .position(|arg| arg == downloads.to_str().unwrap())
            .unwrap();
        assert!(downloads_at > session_at);
        assert!(argv
            .windows(2)
            .any(|pair| pair[0] == "-profile" && pair[1] == "/home/surfos/profile"));
        let mut disposable = plan.clone();
        disposable.disposable = true;
        disposable.downloads = None;
        disposable.session_dir = PathBuf::from("/tmp/surfos-browser-disposable");
        disposable.urls = vec!["https://risky.example".into()];
        let thrown = sandbox_argv(&disposable).unwrap();
        assert!(!thrown.iter().any(|arg| arg.contains("Downloads")));
        assert!(thrown.iter().any(|arg| arg == "--no-remote"));
        assert!(sandbox_argv(&LaunchPlan {
            urls: vec!["-install".into()],
            ..plan.clone()
        })
        .is_err());
        let mut both = plan.clone();
        both.disposable = true;
        assert!(sandbox_argv(&both).is_err());
    }

    #[test]
    fn disposable_session_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("thrown");
        prepare_session(&session, "body { color: #00E5FF; }", true).unwrap();
        let sheet = fs::read_to_string(session.join("profile/chrome/userChrome.css")).unwrap();
        assert!(!sheet.contains("Firefox"));
        let prefs = fs::read_to_string(session.join("profile/user.js")).unwrap();
        assert!(prefs.contains("termsofuse.bypassNotification"));
        assert!(prefs.contains("start.html"));
        assert!(prefs.contains("gfx.webrender.software"));
        destroy_session(&session).unwrap();
        assert!(!session.exists());
        assert!(destroy_session(Path::new("/")).is_err());
    }

    #[test]
    fn card_states_the_limit_and_style_names() {
        let state = BrowserState {
            policies_locked: true,
            confined: true,
            engine_present: false,
            fallback_present: true,
            ublock_pinned: true,
            ublock_installed: true,
            themes_ready: true,
        };
        let card = browser_card(&state);
        assert!(card.limit.contains("No browser is perfectly safe"));
        assert!(card.limit.contains("Firefox ESR"));
        assert!(!card
            .limit
            .to_ascii_lowercase()
            .contains("perfectly safe browser"));
        assert!(posture_ok(&state));
        assert!(!card.rows.iter().find(|row| row.id == "engine").unwrap().ok);
        assert!(
            card.rows
                .iter()
                .find(|row| row.id == "runnable")
                .unwrap()
                .ok
        );
        let dir = tempfile::tempdir().unwrap();
        let native = dir.path().join("surfos-browser");
        let fallback = dir.path().join("esr-bin");
        fs::write(&fallback, b"bin").unwrap();
        let (path, is_fallback) = resolve_engine(&native, std::slice::from_ref(&fallback)).unwrap();
        assert!(is_fallback);
        assert_eq!(path, fallback);
        fs::write(&native, b"bin").unwrap();
        let (path, is_fallback) = resolve_engine(&native, &[fallback]).unwrap();
        assert!(!is_fallback);
        assert_eq!(path, native);
        let notice = "file:///usr/share/surfos/browser/source/fallback.html";
        assert_eq!(launch_urls(true, notice, &[]), vec![notice.to_string()]);
        let secret = [9u8; 32];
        let signature = sign_bytes(&secret, b"engine").unwrap();
        let public = hex_encode(&surfos_common::attest::public_from_secret(&secret));
        assert!(verify_bytes(&public, b"engine", &signature).is_ok());
        assert!(sign_bytes(&surfos_common::attest::TEST_SEED, b"engine").is_err());
        let mut missing = state.clone();
        missing.engine_present = true;
        missing.policies_locked = false;
        assert!(!posture_ok(&missing));
        assert_eq!(style_from_marker("nightwave\n"), Some("nightwave"));
        assert_eq!(
            style_from_colorscheme("[General]\nColorScheme=SurfOSNightwave\n"),
            Some("nightwave")
        );
        assert!(style_from_marker("luna").is_none());
    }
}
