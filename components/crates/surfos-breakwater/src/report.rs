// SPDX-License-Identifier: Apache-2.0
//! The Breakwater report page. It states what was checked and what remains
//! unverifiable. It does not say that every backdoor was removed.

use crate::contain::{ChainRecord, ContainmentReport};
use crate::firmware::FirmwareReport;
use crate::hardware::HardwareReport;
use surfos_browser::BrowserCard;

pub fn render_text(
    hardware: &HardwareReport,
    firmware: &FirmwareReport,
    containment: &ContainmentReport,
    attempts: &[ChainRecord],
    browser: &BrowserCard,
) -> String {
    let mut out = String::new();
    out.push_str("SurfOS Breakwater\n\n");
    out.push_str(hardware.honest_limit);
    out.push_str("\n\n");
    out.push_str(firmware.honest_limit);
    out.push_str("\n\n");
    out.push_str(containment.honest_limit);
    out.push_str("\n\nVerified\n");
    push_lines(&mut out, &firmware.verified);
    out.push_str("Offered, not written\n");
    push_lines(&mut out, &firmware.offered);
    out.push_str("Replaced\n");
    if firmware.replaced.is_empty() {
        out.push_str("- nothing was written\n");
    } else {
        push_lines(&mut out, &firmware.replaced);
    }
    out.push_str("Disabled\n");
    push_lines(&mut out, &firmware.disabled);
    out.push_str("Unverifiable\n");
    push_lines(&mut out, &firmware.unverifiable);
    out.push_str("\nContained devices\n");
    if containment.devices.is_empty() {
        out.push_str("- none reported\n");
    }
    for device in &containment.devices {
        out.push_str(&format!(
            "- {} {} ({})\n",
            device.kind, device.name, device.state
        ));
    }
    out.push_str(&format!(
        "\nIOMMU strict: {}\nUSB default deny: {}\nThunderbolt default deny: {}\nDecoy: {}\n",
        yes(containment.iommu_strict),
        yes(containment.usb_default_deny),
        yes(containment.thunderbolt_default_deny),
        if containment.decoy_enabled {
            "on"
        } else {
            "off"
        }
    ));
    out.push_str(&containment.recommendation);
    out.push_str("\n\nRemote attempts\n");
    if attempts.is_empty() {
        out.push_str("- none recorded\n");
    }
    for attempt in attempts {
        out.push_str(&format!(
            "- {} {} {}/{} {}\n",
            attempt.time_unix, attempt.source, attempt.proto, attempt.port, attempt.payload_sha256
        ));
    }
    out.push_str("\nDisks\n");
    for disk in &hardware.disks {
        out.push_str(&format!("- {}: {}\n", disk.name, disk.detail));
    }
    out.push_str(&format!(
        "Memory test offered: {}\n",
        yes(hardware.memory_test_offered)
    ));
    out.push_str(&hardware.battery.detail);
    out.push_str("\n\nBrowser\n");
    out.push_str(browser.limit);
    out.push('\n');
    for row in &browser.rows {
        let mark = if row.ok { "ok" } else { "missing" };
        out.push_str(&format!("- {mark} {}: {}\n", row.id, row.detail));
    }
    out.push('\n');
    out
}

pub fn render_html(
    hardware: &HardwareReport,
    firmware: &FirmwareReport,
    containment: &ContainmentReport,
    attempts: &[ChainRecord],
    browser: &BrowserCard,
) -> String {
    let text = render_text(hardware, firmware, containment, attempts, browser);
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Breakwater</title></head><body><pre>{}</pre></body></html>\n",
        escape(&text)
    )
}

fn push_lines(out: &mut String, lines: &[String]) {
    if lines.is_empty() {
        out.push_str("- none\n");
        return;
    }
    for line in lines {
        out.push_str("- ");
        out.push_str(line);
        out.push('\n');
    }
}

fn yes(value: bool) -> &'static str {
    if value {
        "yes"
    } else {
        "no"
    }
}

fn escape(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn claims_too_much(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    const FORBIDDEN: &[&str] = &[
        "all backdoors removed",
        "all backdoors are removed",
        "removed all backdoors",
        "implants removed",
        "guaranteed detection",
        "guarantee removal",
        "backdoor-free",
        "backdoors eliminated",
    ];
    FORBIDDEN.iter().any(|phrase| lower.contains(phrase))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contain::{ChainRecord, ContainedDevice};
    use crate::firmware::describe;
    use crate::hardware::{report_from_parts, HardwareInputs, Tri};
    use surfos_browser::{browser_card, BrowserState};

    #[test]
    fn report_is_honest_and_escapes_names() {
        let hardware = report_from_parts(HardwareInputs {
            smart: "",
            thermals: &[],
            battery_percent: None,
            charge_full: None,
            charge_design: None,
            kernel: "",
            secure_boot: Tri::Unknown,
            tpm: Tri::Unknown,
            memory_scheduled: false,
        });
        let firmware = describe(
            "Unknown",
            "Board <script>",
            &[],
            true,
            true,
            "write-protect was not reported",
        );
        let containment = ContainmentReport {
            honest_limit: crate::contain::HONEST_LIMIT,
            iommu_strict: true,
            usb_default_deny: true,
            thunderbolt_default_deny: true,
            devices: vec![ContainedDevice {
                kind: "usb".into(),
                name: "<device>".into(),
                state: "waiting for the owner".into(),
            }],
            amt: true,
            vpro: false,
            ism: false,
            dash: false,
            shared_nic: true,
            other_nic: false,
            recommendation: "Use a USB or PCIe network adapter.".into(),
            decoy_enabled: true,
        };
        let attempts = [ChainRecord {
            time_unix: 1,
            source: "203.0.113.4".into(),
            port: 16992,
            proto: "tcp".into(),
            payload_sha256: "ab".into(),
            prev: "surfos-decoy-chain-v1".into(),
            hash: "cd".into(),
        }];
        let browser = browser_card(&BrowserState {
            policies_locked: true,
            confined: true,
            engine_present: false,
            fallback_present: true,
            ublock_pinned: true,
            ublock_installed: true,
            themes_ready: true,
        });
        let html = render_html(&hardware, &firmware, &containment, &attempts, &browser);
        assert!(html.contains("cannot guarantee detection or removal of hardware-level implants"));
        assert!(html.contains("cannot be sandboxed by software"));
        assert!(html.contains("- nothing was written"));
        assert!(html.contains("&lt;device&gt;"));
        assert!(html.contains("203.0.113.4"));
        assert!(!claims_too_much(&html));
        assert!(html.contains("unverifiable") || html.contains("Unverifiable"));
        assert!(html.contains("No browser is perfectly safe"));
        assert!(html.contains("missing engine"));
    }
}
