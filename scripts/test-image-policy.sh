#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# The container policy must refuse an unsigned SurfOS image.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
policy="$root/os/etc/containers/policy.json"
key="$root/os/usr/lib/surfos/release.pub"
registries="$root/os/etc/containers/registries.d/surfos.yaml"
scope="ghcr.io/spacemoney-io/surfos"

python3 - "$policy" "$key" "$registries" "$scope" <<'PY'
import json
import pathlib
import sys

policy_path, key_path, registries_path, scope = sys.argv[1:]
policy = json.loads(pathlib.Path(policy_path).read_text(encoding="utf-8"))
rules = policy["transports"]["docker"][scope]
if len(rules) != 1 or rules[0].get("type") != "sigstoreSigned":
    raise SystemExit("the image does not require a signature")
if rules[0].get("keyPath") != "/usr/lib/surfos/release.pub":
    raise SystemExit("the image does not use the release key")
if rules[0].get("signedIdentity", {}).get("type") != "matchRepository":
    raise SystemExit("the image signature is not pinned to the repository")
if "insecureAcceptAnything" in json.dumps(rules):
    raise SystemExit("the image accepts an unsigned copy")
text = pathlib.Path(key_path).read_text(encoding="utf-8")
if "BEGIN PUBLIC KEY" not in text or "PRIVATE KEY" in text:
    raise SystemExit("release key must be a public key")
registries = pathlib.Path(registries_path).read_text(encoding="utf-8")
if scope not in registries or "use-sigstore-attachments: true" not in registries:
    raise SystemExit("registries.d does not look up sigstore attachments")
PY

if ! command -v skopeo >/dev/null 2>&1 || ! command -v podman >/dev/null 2>&1; then
    echo "skopeo and podman are required to check the image policy." >&2
    exit 1
fi

tmp="$(mktemp -d)"
name="surfos-policy-reg-$$"
cleanup() {
    podman rm -f "$name" >/dev/null 2>&1 || true
    rm -rf "$tmp"
}
trap cleanup EXIT

port=5000
podman run -d --name "$name" -p "127.0.0.1:${port}:5000" docker.io/library/registry:2 >/dev/null
for _try in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 20; do
    if curl -sf "http://127.0.0.1:${port}/v2/" >/dev/null; then
        break
    fi
    sleep 0.2
done

printf 'x\n' >"$tmp/empty"
cat >"$tmp/Containerfile" <<'EOF'
FROM scratch
COPY empty /empty
EOF
podman build -q -t "127.0.0.1:${port}/surfos:unsigned" -f "$tmp/Containerfile" "$tmp" >/dev/null
podman push --tls-verify=false "127.0.0.1:${port}/surfos:unsigned" >/dev/null

python3 - "$policy" "$key" "$tmp/policy.json" "$port" <<'PY'
import json
import pathlib
import sys

source, key, dest, port = sys.argv[1:]
policy = json.loads(pathlib.Path(source).read_text(encoding="utf-8"))
rule = policy["transports"]["docker"]["ghcr.io/spacemoney-io/surfos"]
rule[0]["keyPath"] = key
policy["transports"]["docker"] = {f"127.0.0.1:{port}/surfos": rule}
pathlib.Path(dest).write_text(json.dumps(policy), encoding="utf-8")
PY

set +e
output="$(skopeo copy --policy "$tmp/policy.json" --src-tls-verify=false \
    "docker://127.0.0.1:${port}/surfos:unsigned" "dir:$tmp/out" 2>&1)"
status=$?
set -e
if [[ "$status" -eq 0 ]]; then
    echo "unsigned image was accepted" >&2
    printf '%s\n' "$output" >&2
    exit 1
fi
if ! printf '%s\n' "$output" | grep -q 'no signature exists'; then
    echo "unsigned image failed for a different reason" >&2
    printf '%s\n' "$output" >&2
    exit 1
fi
echo "unsigned image was rejected"
