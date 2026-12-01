# Security

Design goal: a stranger on the same Wi-Fi can do nothing useful, and a paired device can only do what you explicitly allowed. **None of this has had an independent review, and most of the code has not been compiled or run yet** — treat it as a design plus unverified implementation.

## Threat model
In scope: other hosts on the LAN (passive and active), a malicious paired device, malformed protocol input, hostile file paths. Out of scope: malware on your own computer, physical access, a compromised OS clipboard.

## Controls (implemented in code)
| Control | Where | Verified by execution? |
|---|---|---|
| Mutual TLS, pinned certificate fingerprints, no CA | `net/tls.rs`, `client.rs` | No (not compiled) |
| Explicit approval of every new device; 6-digit comparison code | `server.rs`, `security/pairing.rs` | No |
| Untrusted peers limited to `PairRequest` | `server.rs` dispatch | No (integration test written) |
| Per-transfer user approval; no overwrite; `.part` staging; BLAKE3 verify | `transfer/` | No |
| Path validation: no `..`, absolute, drive letters, `\`, control chars, ADS `:`; symlink-escape checks | `security/paths.rs` | **Yes — 10 tests** |
| Folder sending skips symlinks | `transfer/send.rs` | Test written, not run |
| Shares: default nobody; per-device allow-list; read-only; canonicalised path must stay inside root; private data dir un-shareable; whole-drive/home refused | `shares.rs` | No (13 integration tests written) |
| Pairing prompt rate limit (3/min per source), max 8 open prompts, max 64 inbound connections | `security/ratelimit.rs`, `node.rs` | Limiter: **Yes — 4 tests**; wiring: no |
| Frame size cap (4 MiB), timeouts on every protocol stage | `net/framing.rs` | No |
| Clipboard: off by default, per-device opt-in on **both** sides, size cap, loop prevention, no pre-existing content shared, previews off by default | `clipboard/`, `server.rs` | Gate logic: **Yes — 7 tests**; rest no |
| Local AI: Ollama URL must be loopback; no redirects; documents never leave the machine | `ai/ollama.rs` | Test written, not run |
| Private key file `0600`, identity dir `0700` (Unix); best-effort `icacls` on Windows | `security/identity.rs` | No; **Windows untested** |
| No hardcoded keys, passwords or credentials; keys generated per device | — | by inspection |

## Known gaps / limitations
* The comparison code is displayed on both devices but **there is no code-entry step**; security relies on the users actually comparing it.
* Rate limiting is per source IP and can be bypassed by an attacker with many addresses; the 8-prompt cap bounds the damage.
* The private key is stored unencrypted on disk (OS file permissions only).
* A paired device can see your device name and learn your IP/port; "hide device type" only hides OS type.
* Transfer IDs are derived from file names and sizes, not content; a changed file with the same size fails the hash check and is retried from scratch.
* Tauri capabilities allow the dialog `open` and clipboard text read/write only; the webview CSP is `default-src 'self'`. Commands take file paths from the UI — the UI is trusted code, but a compromised webview could call them, so path inputs are validated again in the core.
* No audit log, no revocation propagation if a device is offline when you disconnect it (it is told when reachable).
* No mesh/relay/internet-sharing exists; do not enable any such feature until routing, consent and authentication are designed and reviewed.

## Reporting
Open a private issue with reproduction steps. Do not post exploit details publicly before a fix.
