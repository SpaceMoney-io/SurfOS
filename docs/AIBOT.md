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
person, and listens on `127.0.0.1:8080` with `AIBOT_EXPOSE=0`. Permission
mode stays `confirm`, including after an abliterated model is selected,
because the model does not decide what the tools may do.

Fleet clones share that owner. A clone cannot enroll a second one. Clone
data lives under `~/.local/share/surfos/aibot/fleet`, which the unit may
write. Inter-bot traffic is limited to loopback. `AIBOT_FLEET_AUTO_APPROVE`
stays `0`, so spawning a clone still asks the owner. The unit keeps
`IPAddressDeny=any` and an explicit localhost allow. Owner-enabled
connectors need outbound HTTPS. systemd cannot name TCP port 443 by itself,
so the unit also allows other addresses for egress. New inbound packets
stay dropped by nftables, and the dashboard is still started on
`127.0.0.1` only.

The hardware, firmware, and remote-attempt report is Breakwater's page,
not a second dashboard inside AI-Bot. Open **Breakwater Report** from the
menu. The limits at the top of that page are the ones that apply.

Open **AI-Bot** from the Cove menu. It asks for a name and a passphrase of
at least 12 characters, then the user unit can start. **AI-Bot Team** and
**AI-Bot Connections** open `http://127.0.0.1:8080/`. Team and Connections
are panels on that page.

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

Breakwater's posture check `aibot` is healthy only when the unit listens
on loopback, exposure is off, recorded clone hosts are loopback addresses,
connector egress is the addressed exception above, and exactly one home
is enrolled.
