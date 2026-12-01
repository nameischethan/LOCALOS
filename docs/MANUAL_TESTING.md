# Manual test plan (needs two real devices on one LAN)

Record results in PROJECT_STATUS.md. Mark each item Pass / Fail / N/A with date, OS and version on each machine. Nothing here has been run yet.

## 0. Preparation
`npm run tauri dev` (or install a build) on devices A and B. Same Wi-Fi/Ethernet. Note each device's IP and port on its Home screen.

## 1. Discovery
- [ ] A and B appear in each other's Nearby Devices within ~10 s, status *Available*.
- [ ] Quit B; A shows it disappear (untrusted) or *Offline* (trusted) within ~20 s. Disconnect Wi-Fi on B without quitting: same.
- [ ] Turn Discovery off on A: B can no longer see A; *Connect by IP* still works.
- [ ] Guest/isolated network: discovery fails gracefully; Home shows the right network state.

## 2. Pairing
- [ ] A clicks Connect: B shows dialog; **codes match** on both. Accept ⇒ both show *Connected*.
- [ ] Repeat; Decline ⇒ A shows a clear message, neither trusts the other.
- [ ] Ignore the dialog for 60 s ⇒ A is told it was declined/timed out.
- [ ] Click Connect repeatedly (≥4×) ⇒ B receives at most 3 dialogs/min, A gets "Too many requests".
- [ ] Disconnect on A ⇒ B shows A as no longer connected.
- [ ] Restart both apps ⇒ trust persists.

## 3. File transfer
- [ ] 1 small file, several files, a folder with subfolders (structure preserved), a name that already exists (receiver gets `name (1).ext`).
- [ ] 1 GB+ file: progress, speed and ETA move sensibly; both sides verify; hash of source = hash of result (`shasum`/`b3sum`).
- [ ] Receiver Declines ⇒ sender shows *Declined*, nothing written.
- [ ] Cancel from sender mid-transfer; cancel from receiver mid-transfer ⇒ both stop quickly, no final file.
- [ ] Pull the network mid-transfer, restore, resend same selection ⇒ resumes (receiver shows non-zero start), final hash matches.
- [ ] Fill the destination disk ⇒ clear failure, no crash.

## 4. Drop / Throw
- [ ] Drag a file over a device card ⇒ card highlights; release ⇒ confirmation; Send ⇒ real transfer appears.
- [ ] Drop on empty area ⇒ choose a device in the dialog.
- [ ] Drop a symlink / unreadable item ⇒ clear message.

## 5. Ghost Clipboard
- [ ] Defaults: everything off. Enable master + per-device on **both** devices only.
- [ ] Copy text on A ⇒ appears on B within ~2 s; no echo; activity log shows 1 sent / 1 received.
- [ ] Text copied *before* enabling is not sent.
- [ ] B turns off "accept" ⇒ A's push is refused with a clear message.
- [ ] Per OS: macOS ☐ Windows ☐ Linux X11 ☐ Linux Wayland ☐ (document behaviour; Wayland may block background reads).

## 6. Shared resources
- [ ] A shares a folder: B sees nothing until A grants B. Grant ⇒ B browses and downloads a file (hash matches).
- [ ] Revoke ⇒ B's next browse fails. Stop sharing ⇒ folder disappears; files untouched.
- [ ] Try sharing `/`, home, and the LOCAL OS data folder ⇒ refused.
- [ ] Symlink inside the share pointing outside ⇒ not listed, not downloadable.

## 7. Local AI
- [ ] Without Ollama: status says so; add PDF + txt; supported question ⇒ matching passages; unrelated question ⇒ "not found"; summary ⇒ extractive bullets.
- [ ] With Ollama (`ollama pull llama3.2`): answers marked "from your documents"; unrelated question ⇒ not found; no network traffic leaves the machine (check with a firewall/`lsof`).
- [ ] Scanned PDF ⇒ clear "needs OCR" error.

## 8. Offline behaviour
- [ ] Disable internet on the router (LAN stays): all of the above still works; Home shows "Internet not reachable (not needed)".
- [ ] Turn Wi-Fi off entirely: Home shows *No local network*; app doesn't crash; recovers when Wi-Fi returns.

## 9. Settings & persistence
- [ ] Rename device ⇒ peers see the new name. Change download folder ⇒ next transfer lands there. Invalid values (empty name, relative path, non-local Ollama URL) are rejected with a message.
- [ ] Theme switch persists across restart.
