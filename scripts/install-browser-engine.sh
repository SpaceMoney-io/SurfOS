#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Install the compiled SurfOS Browser when a pinned tarball is present.
# Otherwise install Firefox ESR for Fedora and mark the session as fallback.
set -euo pipefail

source_root="${1:-/usr/share/surfos/browser/source}"
drop="${2:-/tmp/surfos-engine}"
dest=/usr/lib/surfos/browser
install -d "$dest" /etc/firefox/policies "$dest/distribution" "$dest/lib/distribution"
install -m 0644 "$source_root/policies/policies.json" /etc/firefox/policies/policies.json
install -m 0644 "$source_root/policies/policies.json" "$dest/distribution/policies.json"
install -m 0644 "$source_root/policies/policies.json" "$dest/lib/distribution/policies.json"

tarball=""
for candidate in "$drop"/surfos-browser.tar.xz "$drop"/*.tar.xz "$source_root"/engine/surfos-browser.tar.xz; do
    if [[ -f "$candidate" ]]; then
        tarball="$candidate"
        break
    fi
done

if [[ -n "$tarball" ]]; then
    sums="$drop/SHA256SUMS"
    if [[ ! -f "$sums" ]]; then
        sums="$(dirname "$tarball")/SHA256SUMS"
    fi
    if [[ ! -f "$sums" ]]; then
        echo "engine tarball is missing SHA256SUMS" >&2
        exit 1
    fi
    got="$(sha256sum "$tarball" | awk '{print $1}')"
    if ! grep -q "$got" "$sums"; then
        echo "engine tarball checksum mismatch" >&2
        exit 1
    fi
    sig="$(dirname "$tarball")/engine.sig"
    pub="$(dirname "$tarball")/engine.pub"
    if [[ -f "$sig" && -f "$pub" && -x /usr/bin/surfos-browser ]]; then
        SURFOS_ENGINE_PUBLIC_KEY="$(tr -d '[:space:]' < "$pub")" \
        SURFOS_ENGINE_SIGNATURE="$(tr -d '[:space:]' < "$sig")" \
            /usr/bin/surfos-browser --verify "$tarball"
    fi
    rm -rf "$dest/lib"
    install -d "$dest/lib"
    tar -xJf "$tarball" -C "$dest"
    if [[ ! -x "$dest/lib/surfos-browser" && -x "$dest/surfos-browser" ]]; then
        install -d "$dest/lib"
        find "$dest" -mindepth 1 -maxdepth 1 ! -name lib -exec mv {} "$dest/lib/" \;
    fi
    if [[ ! -x "$dest/lib/surfos-browser" ]]; then
        echo "compiled engine did not contain lib/surfos-browser" >&2
        exit 1
    fi
    if [[ ! -s "$dest/lib/libxul.so" || ! -s "$dest/lib/browser/omni.ja" ]]; then
        echo "engine package is missing libxul or the browser omnijar" >&2
        exit 1
    fi
    printf 'native\n' > "$dest/MODE"
    : > "$dest/FALLBACK_BIN"
    echo "installed compiled SurfOS Browser"
    exit 0
fi

cat > /etc/yum.repos.d/mozilla.repo <<'EOF'
[mozilla]
name=Mozilla Packages
baseurl=https://packages.mozilla.org/rpm/firefox
enabled=1
gpgcheck=1
repo_gpgcheck=0
gpgkey=https://packages.mozilla.org/rpm/firefox/signing-key.gpg
priority=10
skip_if_unavailable=1
EOF
rpm --import https://packages.mozilla.org/rpm/firefox/signing-key.gpg || true
if ! dnf -y install firefox-esr; then
    echo "firefox-esr from the Fedora-targeted Mozilla repo was not installed; using the distribution firefox package" >&2
    dnf -y install firefox
fi
printf 'fallback\n' > "$dest/MODE"
fallback_bin=""
for candidate in /usr/bin/firefox-esr /usr/lib64/firefox-esr/firefox /usr/lib64/firefox-esr/firefox-esr /usr/bin/firefox /usr/lib64/firefox/firefox; do
    if [[ -x "$candidate" ]]; then
        fallback_bin="$candidate"
        break
    fi
done
printf '%s\n' "$fallback_bin" > "$dest/FALLBACK_BIN"
echo "installed distribution browser in fallback mode"
