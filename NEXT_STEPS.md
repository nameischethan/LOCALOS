# NEXT STEPS

**Exact next action:** on a machine with internet, run `cargo test --workspace` in the project root and fix compile errors.

## 1. Rust (networked machine)
1. `cargo fetch`, then `cargo check -p localos-core`. Expect fixes, likely in this order: `net/tls.rs` → `discovery.rs` → `node.rs` → `shares.rs` → `ai/mod.rs`.
2. `cargo test -p localos-core` (114 tests incl. integration over loopback TLS). Fix real bugs; **do not weaken assertions**.
3. `cargo clippy --workspace -- -D warnings`, `cargo fmt`.
4. Commit `Cargo.lock`.

## 2. Frontend
1. `npm install`, `npm run typecheck` — fix TSX errors (never type-checked).
2. `npm run test:frontend`, `python3 scripts/check_api_contract.py`.
3. `npm run build`.

## 3. Tauri
`npm run tauri dev`; fix command-signature errors in `src-tauri/src/commands.rs`; confirm drag-drop and clipboard plugin permissions.

## 4. Real devices
Follow `docs/MANUAL_TESTING.md` on two machines; record results in PROJECT_STATUS.md.

## 5. Later
Code-entry pairing step, share-download resume and folders, OCR, DB migrations, mobile client, QUIC, mesh (design review first), installers/signing.

Only after steps 1–3 pass should a ZIP be called "verified".
