#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
python3 scripts/build_theme_assets.py --check
python3 scripts/validate.py
bash -n scripts/*.sh os/usr/libexec/surfos-firstboot os/usr/libexec/install-aibot.sh os/usr/bin/surfos-aibot-enroll os/usr/bin/surfos-aibot-open os/usr/bin/surfos-flagon os/usr/libexec/surfos-live-confirm os/etc/greenboot/check/required.d/01-surfos.sh os/ci-screens/usr/libexec/surfos-ci-tour os/ci-screens/usr/libexec/surfos-ci-mount
bash scripts/test-live-confirm.sh
bash scripts/test-image-policy.sh
scripts/check-esr-update.sh
scripts/build-browser.sh --check
cargo fmt --check --manifest-path components/Cargo.toml --all
cargo test --locked --manifest-path components/Cargo.toml --workspace
cargo clippy --locked --manifest-path components/Cargo.toml --workspace --all-targets -- -D warnings
echo "SurfOS checks passed"
