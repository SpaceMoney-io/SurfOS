#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Create a local signing key outside the git work tree.
# The secret is never printed and never written into this repository.
set -euo pipefail

dest="${SURFOS_KEY_DIR:-$HOME/.surfos-keys}"
mkdir -p "$dest"
chmod 700 "$dest"

if [[ "$dest" == "$(pwd)"* ]]; then
    echo "Refusing to write keys inside the repository." >&2
    exit 2
fi

umask 077
if [[ ! -f "$dest/signing.seed" ]]; then
    head -c 32 /dev/urandom >"$dest/signing.seed"
fi
chmod 600 "$dest/signing.seed"
echo "Seed file: $dest/signing.seed"
echo "This script does not print the seed. Load it into SURFOS_SIGNING_KEY yourself, then run scripts/sign-catalog.sh."
echo "Install only the matching public key into the image at /usr/share/surfos/keys/catalog.pub."
