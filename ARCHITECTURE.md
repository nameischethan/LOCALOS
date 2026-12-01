# Architecture

## Layers
```
React UI (src/)  ──invoke / listen──▶  Tauri shell (src-tauri/)  ──calls──▶  localos-core::Node
  pages, store                           33 commands, event forwarding          all business logic
                                         OS clipboard adapter                   (tested without a UI)
```
The shell contains no business logic. `localos-core` is a plain Rust library so it can be tested headlessly (two `Node`s in one process talk over loopback TLS) and reused by a future mobile client.

## Core modules (`crates/localos-core/src`)
| Module | Responsibility |
|---|---|
| `node` | The running instance: identity, DB, listener, discovery, peer registry, prompts, transfers, clipboard loop, connection cap |
| `server` / `client` | Inbound dispatch (untrusted peers may only `PairRequest`) / outbound TLS + Hello + fingerprint pinning |
| `net::tls`, `net::framing` | Mutual TLS with self-signed certs; `[kind u8][len u32][payload]` frames, 4 MiB cap |
| `security::{identity,pairing,paths,ratelimit}` | Cert/key generation, verification code, path validation & symlink-safe resolution, pairing rate limit |
| `discovery` | mDNS advertise/browse `_localos._tcp` |
| `transfer::{send,receive,progress}` | Chunked (1 MiB) BLAKE3-verified transfer, `.part` staging, resume, cancel, speed/ETA |
| `clipboard::{mod,gate}` | Text sync; gate does de-dup and loop prevention; OS access through the `ClipboardBackend` trait |
| `shares` | Owner ACLs, browse/download serving and client |
| `ai::{extract,retrieval,ollama,mod}` | Text/PDF extraction, BM25-style retrieval, "supported vs unsupported" decision, loopback-only Ollama client |
| `database` | SQLite: settings, devices (trust), transfers, shares, clipboard log |

## Connection & trust model
1. Each device generates a self-signed certificate at first run; its **device ID is the BLAKE3 fingerprint** of that certificate. No CA, no accounts.
2. Every connection is mutual TLS. The TLS layer accepts any certificate (it still verifies the handshake signature, proving key possession); **trust is decided at the application layer** by pinned fingerprint in the `devices` table.
3. Hello/HelloAck exchange names, protocol version and the sender's *listening port*. HelloAck says whether the peer currently trusts you.
4. Pairing: initiator sends `PairRequest`; the other user sees a dialog with a 6-digit code derived from both fingerprints (a relaying attacker produces different codes on each side). Accept ⇒ both sides store the fingerprint as trusted.
5. All later connections to a known device must present the pinned certificate (`connect_session(expected_fp)`), blocking impersonation at the same IP.

## Transfer protocol (one TLS connection per transfer)
`TransferOffer{files,total}` → receiver validates every path and sizes, asks the user → `TransferAccept{offsets}` → per file: `FileStart`, data frames, `FileEnd{blake3}` → `FileResult` → `TransferDone`.
* Receiver writes to `<downloads>/.localos-partial/<peer16>-<id>/<n>.part`, verifies size + BLAKE3, then moves into place without overwriting (`name (1).ext`).
* The transfer ID is a hash of (sender, peer, file list), so retrying the same selection finds the partial files and resumes; the sender re-hashes the skipped prefix so the final hash still covers the whole file.
* Cancel: sender checks between chunks; receiver races the read against cancellation.

## Events (core → UI)
`devices-changed`, `discovery-error`, `settings-changed`, `pair-request`, `pair-resolved`, `pair-waiting`, `pair-finished`, `transfer-request`, `transfer-request-closed`, `transfer-update`, `history-changed`, `shares-changed`, `clipboard-activity`, `clipboard-error`. Verified by `scripts/check_api_contract.py` against the frontend listeners.

## Offline behaviour
Nothing in the core calls out to the internet. `network_status` distinguishes three situations: **no LAN** / **LAN but no devices** / **LAN with devices**, and probes internet reachability separately (informational only). All fonts are system fonts.

## QUIC later
All transport is behind `net::Io` (any async byte stream) plus `connect_session` / `handle_connection`. A QUIC implementation replaces those two functions and `net::tls`; the protocol messages, transfer logic and UI are unchanged.

## Human Mesh — future, disabled
Not implemented, by design. Intended shape: a `Relay` message type and a peer-gossip resource index layered on the existing pinned-fingerprint trust graph, requiring (a) explicit per-hop consent, (b) authenticated routing, (c) rate limits, and (d) no internet-sharing until all three exist. No routing code or UI toggle exists in this version.

## Extensibility
* Images/files on the clipboard: new `Msg` variants + a new `ClipboardBackend` method; the gate and consent model stay.
* Mobile: a client speaking the same TLS + framing protocol (mDNS via platform APIs).
