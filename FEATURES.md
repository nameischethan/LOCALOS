# Features — honest status

Legend: **Written** = code exists. **Compiled** = built by cargo/tsc. **Tested** = automated tests executed and passed. **Real devices** = verified on physical machines.
As of this snapshot, **nothing is Compiled as a whole and nothing is verified on real devices.** Only std-only modules were compiled in isolation (35 Rust unit tests) plus 9 Node tests for pure TS.

| Feature | Written | Compiled | Tested (executed) | Real devices |
|---|---|---|---|---|
| Workspace / manifests | Yes | Manifest loads (`cargo metadata --offline`) | – | – |
| Path safety, rate limiter, progress, clipboard gate, retrieval | Yes | Yes (isolated, rustc) | Yes (35 tests) | No |
| mDNS discovery + manual connect by IP | Yes | No | No | No |
| Mutual TLS, pinned fingerprints | Yes | No | No (tests written) | No |
| Pairing + approval + 6-digit code | Yes | No | No (tests written) | No |
| File transfer: chunked, BLAKE3, resume, cancel | Yes | No | No (14 tests written) | No |
| Ghost Clipboard (text) | Yes | No | Gate only (7) | No |
| Drop / Throw UI | Yes | No | Drop-target math only (Node) | No |
| Shared resources (read-only, ACL) | Yes | No | No (13 tests written) | No |
| Local AI (retrieval; optional Ollama) | Yes | No | Retrieval only (9) | No |
| SQLite persistence | Yes | No (needs rusqlite) | No (8 tests written) | No |
| Offline-first state classification | Yes | No | No | No |
| Tauri shell (33 commands, 14 events) | Yes | No | Contract script passes | No |
| 9 React screens | Yes | No (no tsc available) | – | No |
| Security hardening (limits, perms) | Yes | No | Partly | No |
| Docs | Yes | – | – | – |

## Not implemented
* Mobile/phone client · Human Mesh (design only) · QUIC (seam only) · OCR for scanned PDFs · image/file clipboard · resume for share downloads · DB migrations · code-entry pairing step · installers/signing.

## Counts
Planned feature areas: 14. Written: 14 (4 of them partly: share download single-file only, clipboard text-only, AI without OCR, pairing display-only code). Compiled end-to-end: 0. Executed-test coverage: 35 of 114 Rust tests, 9 of 9 frontend tests.
