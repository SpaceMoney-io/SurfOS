# AI-Bot on SurfOS

AI-Bot is installed from a pinned source archive recorded in
`os/usr/share/surfos/aibot.lock`. The image build checks the SHA-256 before
it installs the tree into `/usr/lib/surfos/aibot-venv`. A running system does
not download a newer copy on its own.

Tide replaces the whole image, including that pin, only after a signed
manifest matches. AI-Bot's own `update-verify` command can check a bundle,
and SurfOS does not let it apply one.

## Who can use it

The first person who finishes enrollment is the only owner. The marker is
`~/.local/share/surfos/aibot/ENROLLED`. If another home already has that
marker, enrollment stops. The service is a per-user unit, runs as that
person, and listens on `127.0.0.1:8080` with `AIBOT_EXPOSE=0` and
`IPAddressDeny=any`. Permission mode stays `confirm`, including after an
abliterated model is selected, because the model does not decide what the
tools may do.

Open **AI-Bot** from the Cove menu. It asks for a name and a passphrase of
at least 12 characters, then the user unit can start.

## Model Finder

`surfos-finder search` reads the Hub for recent abliterated weights when the
network works. If the network does not work, it prints `offline` and does
not download. A candidate must be:

- GGUF or safetensors
- large enough to be a weight file
- published with a SHA-256
- from a repository with at least 1000 downloads and 10 likes
- free of pickle, `.bin`, `.pt`, and `trust_remote_code`

The command prints the license and size. `surfos-finder choose --confirm
--dest ...` is the only path that downloads. After the checksum matches, it
asks Breakwater to scan the file and AI-Bot's inspector to record the
expected digest. The runtime environment it writes keeps the model server
on `127.0.0.1` and the permission mode on `confirm`.

Breakwater's posture check `aibot` is healthy only when the unit is
loopback-only, exposure is off, and exactly one home is enrolled.
