# LOCAL OS — The Internet Around You

A local-first desktop app that connects nearby devices into a private ecosystem: discover devices, send files and folders directly, sync clipboard text, share chosen folders, and ask a local AI about your documents. No accounts, no cloud, no internet required — only a shared Wi-Fi/LAN.

> **Status: work in progress — not yet built or run end-to-end.** The code is written but, as of the last session, the full workspace has **never been compiled** (the authoring sandbox had no network access to download dependencies). 44 tests that need no external libraries have been executed and pass. See [PROJECT_STATUS.md](PROJECT_STATUS.md) for exactly what is verified and what is not. Please run the steps below on a networked machine first and expect to fix some compile errors.

## Stack
Tauri 2 (Rust) · React 18 + TypeScript + Vite · Tailwind CSS 3 · SQLite (rusqlite, bundled) · BLAKE3 · mDNS/DNS-SD (`mdns-sd`) · mutual TLS (rustls, self-signed pinned certificates) · optional local AI via Ollama.
Version numbers in `Cargo.toml`/`package.json` were chosen from memory and **have not been resolved against the registries yet**; commit `Cargo.lock` and `package-lock.json` after the first successful install.

## Layout
```
crates/localos-core/   all backend logic (no Tauri dependency, testable headless)
src-tauri/             thin Tauri 2 shell: commands, events, OS clipboard adapter
src/                   React UI (pages, components, services, store, types, utils)
tests/frontend/        Node tests for pure TS logic
scripts/               icon generator, frontend↔backend contract checker
docs/                  manual test plan
```

## Prerequisites
* Rust ≥ 1.77 (`rustup`), Node ≥ 18 (≥ 22 to run the frontend logic tests)
* **Linux:** `libwebkit2gtk-4.1-dev libsoup-3.0-dev libgtk-3-dev librsvg2-dev libssl-dev build-essential libxdo-dev`
* **macOS:** Xcode command-line tools · **Windows:** WebView2 + MSVC build tools

## Run
```bash
npm install
npm run tauri dev        # development app
npm run tauri build      # installers in src-tauri/target/release/bundle
```

## Test
```bash
cargo test --workspace                       # 114 Rust tests (unit + integration over real loopback TLS)
cargo test -p localos-core --test file_transfer -- --nocapture
npm run test:frontend                        # 9 Node tests (pure TS logic)
python3 scripts/check_api_contract.py        # frontend invoke() names/args ↔ Rust commands, events
npm run typecheck                            # tsc --noEmit
cargo clippy --workspace -- -D warnings
```
Manual, two-device test plan: [docs/MANUAL_TESTING.md](docs/MANUAL_TESTING.md).

## Using it
1. Start LOCAL OS on two devices on the same network. They appear under **Nearby Devices** (or use **Connect by IP**; the Home screen shows each device's address).
2. Click **Connect**. The other device sees an approval dialog; both show the same 6-digit code — compare them, then Accept.
3. Send files from **File Transfer** or by dragging onto a device in **Drop / Throw**. The receiver approves every transfer.
4. Optional: **Ghost Clipboard** (per-device opt-in on both sides), **Shared Resources** (per-folder, per-device, read-only), **Local AI** (works without Ollama in excerpt mode).

## Platform notes
* Only the current development machine class has been targeted; **no platform has been tested**. Do not assume macOS/Windows/Linux support until each has been tested.
* mDNS can be blocked by guest Wi-Fi, client isolation, VPNs or firewalls; use *Connect by IP*.
* Linux/Wayland may block background clipboard reads (Ghost Clipboard).
* Phones are **not** supported yet (no mobile client exists).
* Scanned (image-only) PDFs are not supported by Local AI.

## Docs
[ARCHITECTURE.md](ARCHITECTURE.md) · [FEATURES.md](FEATURES.md) · [SECURITY.md](SECURITY.md) · [PROJECT_STATUS.md](PROJECT_STATUS.md) · [NEXT_STEPS.md](NEXT_STEPS.md)
