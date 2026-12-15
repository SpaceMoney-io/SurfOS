// SPDX-License-Identifier: Apache-2.0
//! First-boot hardware report. These checks read health and firmware state.
//! They do not claim a machine is free of implants.

use serde::Serialize;

pub const HONEST_LIMIT: &str = "\
This check detects, updates, and can re-flash known firmware issues and \
misconfigurations. It cannot guarantee detection or removal of hardware-level \
implants.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tri {
    Present,
    Absent,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiskHealth {
    pub name: String,
    pub passed: Option<bool>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Thermal {
    pub name: String,
    pub millidegree: i64,
    pub hot: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BatteryHealth {
    pub present: bool,
    pub percent: Option<u8>,
    pub health_percent: Option<u8>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub id: String,
    pub state: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HardwareReport {
    pub honest_limit: &'static str,
    pub disks: Vec<DiskHealth>,
    pub memory_test_offered: bool,
    pub memory_test_scheduled: bool,
    pub thermals: Vec<Thermal>,
    pub battery: BatteryHealth,
    pub kernel_errors: Vec<String>,
    pub secure_boot: Tri,
    pub tpm: Tri,
    pub findings: Vec<Finding>,
}

pub struct HardwareInputs<'a> {
    pub smart: &'a str,
    pub thermals: &'a [(String, i64)],
    pub battery_percent: Option<u8>,
    pub charge_full: Option<u64>,
    pub charge_design: Option<u64>,
    pub kernel: &'a str,
    pub secure_boot: Tri,
    pub tpm: Tri,
    pub memory_scheduled: bool,
}

pub fn report_from_parts(input: HardwareInputs<'_>) -> HardwareReport {
    let HardwareInputs {
        smart,
        thermals,
        battery_percent,
        charge_full,
        charge_design,
        kernel,
        secure_boot,
        tpm,
        memory_scheduled,
    } = input;
    let battery_present = battery_percent.is_some() || charge_full.is_some();
    let health_percent = match (charge_full, charge_design) {
        (Some(full), Some(design)) if design > 0 => Some(
            u8::try_from((full.saturating_mul(100)) / design)
                .unwrap_or(100)
                .min(100),
        ),
        _ => None,
    };
    let battery_detail = match health_percent {
        Some(health) if health < 70 => {
            format!("battery holds about {health}% of its design capacity")
        }
        Some(health) => format!("battery holds about {health}% of its design capacity"),
        None if battery_present => {
            "battery is present and its design capacity was not readable".into()
        }
        None => "no battery was reported".into(),
    };
    HardwareReport {
        honest_limit: HONEST_LIMIT,
        disks: parse_smart(smart),
        memory_test_offered: true,
        memory_test_scheduled: memory_scheduled,
        thermals: thermals
            .iter()
            .map(|(name, millidegree)| Thermal {
                name: name.clone(),
                millidegree: *millidegree,
                hot: *millidegree >= 90_000,
            })
            .collect(),
        battery: BatteryHealth {
            present: battery_present,
            percent: battery_percent,
            health_percent,
            detail: battery_detail,
        },
        kernel_errors: kernel_errors(kernel),
        secure_boot,
        tpm,
        findings: Vec::new(),
    }
}

pub fn parse_smart(text: &str) -> Vec<DiskHealth> {
    if text.trim().is_empty() {
        return vec![DiskHealth {
            name: "disk".into(),
            passed: None,
            detail: "SMART data was not available".into(),
        }];
    }
    let passed = if text.to_ascii_lowercase().contains("failed") {
        Some(false)
    } else if text.to_ascii_lowercase().contains("passed") {
        Some(true)
    } else {
        None
    };
    let detail = if passed == Some(false) {
        "SMART reported a failing disk".into()
    } else if passed == Some(true) {
        "SMART overall health passed".into()
    } else {
        "SMART output was not a pass or a fail".into()
    };
    vec![DiskHealth {
        name: "disk".into(),
        passed,
        detail,
    }]
}

pub fn kernel_errors(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| {
            let lower = line.to_ascii_lowercase();
            lower.contains("hardware error")
                || lower.contains("i/o error")
                || lower.contains("mce:")
                || lower.contains("smart")
        })
        .take(50)
        .map(|line| line.trim().to_string())
        .collect()
}

pub fn memory_test_note(scheduled: bool) -> &'static str {
    if scheduled {
        "A full memory test was requested. It runs on a later boot and is not a guarantee that every fault will be found."
    } else {
        "A full memory test is optional. SurfOS does not run one unless you ask."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_thermal_battery_and_kernel_lines() {
        let report = report_from_parts(HardwareInputs {
            smart: "SMART overall-health self-assessment test result: PASSED",
            thermals: &[("cpu".into(), 95_000), ("board".into(), 40_000)],
            battery_percent: Some(80),
            charge_full: Some(70),
            charge_design: Some(100),
            kernel: "ok\n[Hardware Error]: Machine Check\nnote\n",
            secure_boot: Tri::Present,
            tpm: Tri::Unknown,
            memory_scheduled: false,
        });
        assert!(report.honest_limit.contains("cannot guarantee"));
        assert_eq!(report.disks[0].passed, Some(true));
        assert!(report.thermals[0].hot);
        assert!(!report.thermals[1].hot);
        assert_eq!(report.battery.health_percent, Some(70));
        assert_eq!(report.kernel_errors.len(), 1);
        assert!(report.memory_test_offered);
        assert!(!report.memory_test_scheduled);
        let failed = parse_smart("self-assessment test result: FAILED");
        assert_eq!(failed[0].passed, Some(false));
    }
}
