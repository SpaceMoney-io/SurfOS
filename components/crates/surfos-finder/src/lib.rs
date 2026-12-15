// SPDX-License-Identifier: Apache-2.0
//! Chooses a local model that fits the machine.
//!
//! The search prefers recent abliterated weights, but only GGUF and
//! safetensors files with a published SHA-256 are eligible. Pickle and
//! trust-remote-code repositories are rejected. Nothing is downloaded
//! until the owner confirms, and the runtime stays on a loopback URL with
//! the permission gate left on.

#![forbid(unsafe_code)]

use serde_json::Value;
use thiserror::Error;

pub const MIN_DOWNLOADS: u64 = 1_000;
pub const MIN_LIKES: u64 = 10;
const MIN_MODEL_BYTES: u64 = 10_000_000;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum FinderError {
    #[error("model search is offline")]
    Offline,
    #[error("model catalog was not usable")]
    Catalog,
    #[error("no model fit this machine")]
    NoneFit,
    #[error("the owner has not confirmed the download")]
    Unconfirmed,
    #[error("model address is not allowed")]
    Address,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hardware {
    pub ram_mib: u64,
    pub vram_mib: u64,
    pub disk_free_mib: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoFile {
    pub path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub id: String,
    pub downloads: u64,
    pub likes: u64,
    pub gated: bool,
    pub private: bool,
    pub last_modified: String,
    pub license: String,
    pub trust_remote_code: bool,
    pub abliterated: bool,
    pub files: Vec<RepoFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub repo: String,
    pub file: String,
    pub format: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub license: String,
    pub downloads: u64,
    pub likes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadPlan {
    pub url: String,
    pub sha256: String,
    pub scan_argv: Vec<String>,
    pub inspect_argv: Vec<String>,
    pub runtime_env: String,
    pub llama_argv: Vec<String>,
}

pub fn memory_budget_bytes(hardware: &Hardware) -> u64 {
    let ram = hardware.ram_mib.saturating_mul(1024 * 1024);
    let vram = hardware.vram_mib.saturating_mul(1024 * 1024);
    let accel = if vram > 0 {
        vram.saturating_mul(85) / 100
    } else {
        ram.saturating_mul(50) / 100
    };
    let disk = hardware
        .disk_free_mib
        .saturating_mul(1024 * 1024)
        .saturating_mul(80)
        / 100;
    accel.min(disk)
}

pub fn parse_meminfo_mib(text: &str) -> Option<u64> {
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kb / 1024);
        }
    }
    None
}

fn safe_format(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".gguf") {
        Some("gguf")
    } else if lower.ends_with(".safetensors") {
        Some("safetensors")
    } else {
        None
    }
}

fn forbidden_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".bin", ".pt", ".pth", ".pkl", ".pickle"]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
}

fn sha256_field(value: &Value) -> Option<String> {
    let oid = value
        .get("lfs")
        .and_then(|lfs| lfs.get("oid"))
        .and_then(Value::as_str)?;
    let hex = oid.strip_prefix("sha256:").unwrap_or(oid);
    if hex.len() == 64 && hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

pub fn parse_hub(bytes: &[u8]) -> Result<Vec<Repo>, FinderError> {
    let rows: Vec<Value> = serde_json::from_slice(bytes).map_err(|_| FinderError::Catalog)?;
    let mut repos = Vec::new();
    for row in rows {
        let id = row
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if id.is_empty() || id.contains("..") || id.contains(' ') {
            continue;
        }
        let tags: Vec<String> = row
            .get("tags")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let card = row.get("cardData").cloned().unwrap_or(Value::Null);
        let license = card
            .get("license")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let blob = format!("{tags:?} {card}");
        let trust_remote_code = blob.to_ascii_lowercase().contains("trust_remote_code")
            || tags.iter().any(|tag| tag == "custom_code");
        let abliterated = id.to_ascii_lowercase().contains("abliterat")
            || tags
                .iter()
                .any(|tag| tag.to_ascii_lowercase().contains("abliterat"));
        let gated = !matches!(
            row.get("gated"),
            None | Some(Value::Null) | Some(Value::Bool(false))
        );
        let mut files = Vec::new();
        if let Some(siblings) = row.get("siblings").and_then(Value::as_array) {
            for sibling in siblings {
                let path = sibling
                    .get("rfilename")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if path.is_empty() || forbidden_name(path) || safe_format(path).is_none() {
                    continue;
                }
                let Some(sha) = sha256_field(sibling) else {
                    continue;
                };
                let size = sibling
                    .get("size")
                    .and_then(Value::as_u64)
                    .or_else(|| {
                        sibling
                            .get("lfs")
                            .and_then(|lfs| lfs.get("size"))
                            .and_then(Value::as_u64)
                    })
                    .unwrap_or(0);
                if size < MIN_MODEL_BYTES {
                    continue;
                }
                files.push(RepoFile {
                    path: path.to_string(),
                    size_bytes: size,
                    sha256: sha,
                });
            }
        }
        repos.push(Repo {
            id,
            downloads: row.get("downloads").and_then(Value::as_u64).unwrap_or(0),
            likes: row.get("likes").and_then(Value::as_u64).unwrap_or(0),
            gated,
            private: row.get("private").and_then(Value::as_bool).unwrap_or(false),
            last_modified: row
                .get("lastModified")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            license,
            trust_remote_code,
            abliterated,
            files,
        });
    }
    Ok(repos)
}

pub fn choose(repos: &[Repo], hardware: &Hardware) -> Result<Candidate, FinderError> {
    let budget = memory_budget_bytes(hardware);
    let mut ordered: Vec<&Repo> = repos
        .iter()
        .filter(|repo| {
            repo.abliterated
                && !repo.private
                && !repo.gated
                && !repo.trust_remote_code
                && repo.downloads >= MIN_DOWNLOADS
                && repo.likes >= MIN_LIKES
        })
        .collect();
    ordered.sort_by(|left, right| right.last_modified.cmp(&left.last_modified));
    for repo in ordered {
        let mut fitting: Vec<&RepoFile> = repo
            .files
            .iter()
            .filter(|file| file.size_bytes <= budget)
            .collect();
        fitting.sort_by(|left, right| {
            let left_q4 = left.path.contains("Q4");
            let right_q4 = right.path.contains("Q4");
            right_q4
                .cmp(&left_q4)
                .then(left.size_bytes.cmp(&right.size_bytes))
        });
        if let Some(file) = fitting.first() {
            return Ok(Candidate {
                repo: repo.id.clone(),
                file: file.path.clone(),
                format: safe_format(&file.path).unwrap_or("gguf").to_string(),
                size_bytes: file.size_bytes,
                sha256: file.sha256.clone(),
                license: repo.license.clone(),
                downloads: repo.downloads,
                likes: repo.likes,
            });
        }
    }
    Err(FinderError::NoneFit)
}

pub fn plan_download(
    candidate: &Candidate,
    dest: &str,
    confirmed: bool,
) -> Result<DownloadPlan, FinderError> {
    if !confirmed {
        return Err(FinderError::Unconfirmed);
    }
    if dest.contains("..") || dest.contains('\n') || candidate.repo.contains("..") {
        return Err(FinderError::Address);
    }
    let url = format!(
        "https://huggingface.co/{}/resolve/main/{}",
        candidate.repo, candidate.file
    );
    if !url.starts_with("https://huggingface.co/") {
        return Err(FinderError::Address);
    }
    let model_name = candidate
        .file
        .rsplit('/')
        .next()
        .unwrap_or("model")
        .trim_end_matches(".gguf")
        .trim_end_matches(".safetensors");
    Ok(DownloadPlan {
        url,
        sha256: candidate.sha256.clone(),
        scan_argv: vec![
            "surfos-breakwater".into(),
            "scan".into(),
            dest.into(),
        ],
        inspect_argv: vec![
            "aibot".into(),
            "inspect".into(),
            dest.into(),
            "--expected-sha256".into(),
            candidate.sha256.clone(),
        ],
        runtime_env: format!(
            "AIBOT_HOST=127.0.0.1\nAIBOT_EXPOSE=0\nAIBOT_BASE_URL=http://127.0.0.1:11434/v1\nAIBOT_MODEL={model_name}\nAIBOT_PERMISSION_MODE=confirm\nAIBOT_ALLOW_SELF_MODIFY=0\n"
        ),
        llama_argv: vec![
            "llama-server".into(),
            "-m".into(),
            dest.into(),
            "--host".into(),
            "127.0.0.1".into(),
            "--port".into(),
            "8081".into(),
        ],
    })
}

#[derive(Debug)]
struct LockFile {
    commit: String,
    sha256: String,
}

pub fn lock_is_well_formed(text: &str) -> bool {
    let Ok(lock) = toml_like(text) else {
        return false;
    };
    lock.commit.len() == 40
        && lock.commit.chars().all(|ch| ch.is_ascii_hexdigit())
        && lock.sha256.len() == 64
        && lock.sha256.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn toml_like(text: &str) -> Result<LockFile, ()> {
    let mut commit = String::new();
    let mut sha256 = String::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("commit") {
            commit = unquote(value);
        } else if let Some(value) = line.strip_prefix("sha256") {
            sha256 = unquote(value);
        }
    }
    if commit.is_empty() || sha256.is_empty() {
        return Err(());
    }
    Ok(LockFile { commit, sha256 })
}

fn unquote(value: &str) -> String {
    value
        .trim()
        .trim_start_matches('=')
        .trim()
        .trim_matches('"')
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hardware() -> Hardware {
        Hardware {
            ram_mib: 16 * 1024,
            vram_mib: 8 * 1024,
            disk_free_mib: 64 * 1024,
        }
    }

    fn sample() -> Vec<u8> {
        br#"[
          {"id":"good/abliterated-qwen","downloads":5000,"likes":40,"private":false,"gated":false,
           "lastModified":"2026-06-01T00:00:00.000Z","tags":["abliterated","gguf"],
           "cardData":{"license":"apache-2.0"},
           "siblings":[{"rfilename":"model.Q4_K_M.gguf","size":4000000000,"lfs":{"oid":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","size":4000000000}}]},
          {"id":"good/abliterated-pickle","downloads":9000,"likes":80,"tags":["abliterated"],
           "siblings":[{"rfilename":"pytorch_model.bin","size":4000000000,"lfs":{"oid":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}}]},
          {"id":"good/abliterated-code","downloads":9000,"likes":80,"tags":["abliterated","custom_code"],
           "siblings":[{"rfilename":"model.safetensors","size":2000000000,"lfs":{"oid":"cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"}}]},
          {"id":"new/abliterated-tiny","downloads":50,"likes":1,"tags":["abliterated"],
           "siblings":[{"rfilename":"tiny.gguf","size":20000000,"lfs":{"oid":"dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd"}}]}
        ]"#
        .to_vec()
    }

    #[test]
    fn picks_the_reputable_gguf_and_rejects_unsafe_files() {
        let repos = parse_hub(&sample()).unwrap();
        let chosen = choose(&repos, &hardware()).unwrap();
        assert_eq!(chosen.repo, "good/abliterated-qwen");
        assert_eq!(chosen.format, "gguf");
        assert_eq!(chosen.license, "apache-2.0");
        assert!(chosen.sha256.chars().all(|ch| ch == 'a'));
    }

    #[test]
    fn oversized_and_offline_do_not_download() {
        let repos = parse_hub(&sample()).unwrap();
        let tiny = Hardware {
            ram_mib: 512,
            vram_mib: 0,
            disk_free_mib: 256,
        };
        assert_eq!(choose(&repos, &tiny), Err(FinderError::NoneFit));
        let chosen = choose(&repos, &hardware()).unwrap();
        assert_eq!(
            plan_download(&chosen, "/var/home/surfer/Models/model.gguf", false),
            Err(FinderError::Unconfirmed)
        );
    }

    #[test]
    fn confirmed_plan_stays_on_loopback_and_scans() {
        let repos = parse_hub(&sample()).unwrap();
        let chosen = choose(&repos, &hardware()).unwrap();
        let plan = plan_download(&chosen, "/var/home/surfer/Models/model.gguf", true).unwrap();
        assert!(plan
            .url
            .starts_with("https://huggingface.co/good/abliterated-qwen/"));
        assert!(plan.runtime_env.contains("AIBOT_PERMISSION_MODE=confirm"));
        assert!(plan.runtime_env.contains("127.0.0.1"));
        assert!(!plan.runtime_env.contains("0.0.0.0"));
        assert_eq!(plan.scan_argv[0], "surfos-breakwater");
        assert_eq!(plan.inspect_argv[0], "aibot");
        assert!(plan.llama_argv.contains(&"127.0.0.1".to_string()));
        assert!(parse_meminfo_mib("MemTotal:       16384000 kB\n").unwrap() > 15000);
    }

    #[test]
    fn recorded_archive_lock_matches_the_pinned_commit() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../os/usr/share/surfos/aibot.lock");
        let text = std::fs::read_to_string(path).unwrap();
        assert!(lock_is_well_formed(&text));
        assert!(text.contains("32b3de2c84c3cd8d58a21027dfddf19b9efcc889"));
        assert!(text.contains("7b6e869dbfc01f4e3d026e4a1b1143fe668672a9b9849a25f1d7f406e2b50713"));
    }
}
