#!/usr/bin/env python3
"""Static check that the React frontend and the Rust backend agree.

1. Every `call("name", { args })` in src/services/api.ts maps to a #[tauri::command]
   that is registered in generate_handler![...], and the argument names match
   (Tauri exposes Rust snake_case args as camelCase to JS).
2. Every registered command is used by the frontend (no dead commands).
3. Every event the frontend listens for is emitted somewhere in the Rust code.
Exit code 1 on any mismatch.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def camel(s: str) -> str:
    head, *rest = s.split("_")
    return head + "".join(w.capitalize() for w in rest)


def main() -> int:
    api = (ROOT / "src/services/api.ts").read_text()
    sync = (ROOT / "src/services/sync.ts").read_text()
    commands_rs = (ROOT / "src-tauri/src/commands.rs").read_text()
    lib_rs = (ROOT / "src-tauri/src/lib.rs").read_text()
    core_src = "\n".join(p.read_text() for p in (ROOT / "crates/localos-core/src").rglob("*.rs"))
    errors = []

    # Rust side: command name -> set of JS arg names (State/AppHandle params excluded)
    rust = {}
    for m in re.finditer(r"#\[tauri::command\]\s*pub (?:async )?fn (\w+)\((.*?)\)\s*(?:->|\{)", commands_rs, re.S):
        name, params = m.group(1), m.group(2)
        args = set()
        for p in re.split(r",\s*(?![^<]*>)", params):
            p = p.strip()
            if not p or "State<" in p:
                continue
            args.add(camel(p.split(":")[0].strip()))
        rust[name] = args

    registered = set(re.findall(r"commands::(\w+)", lib_rs))
    for name in rust:
        if name not in registered:
            errors.append(f"command '{name}' is defined but not registered in generate_handler!")
    for name in registered:
        if name not in rust:
            errors.append(f"command '{name}' is registered but not defined")

    # Frontend side
    used = {}
    for m in re.finditer(r'call<[^>]*(?:<[^>]*>)?[^>]*>\("(\w+)"(?:,\s*\{([^}]*)\})?\)', api):
        name, argtxt = m.group(1), m.group(2) or ""
        keys = set()
        for part in argtxt.split(","):
            part = part.strip()
            if part:
                keys.add(part.split(":")[0].strip())
        used[name] = keys
    for name, keys in used.items():
        if name not in rust:
            errors.append(f"frontend calls unknown command '{name}'")
        elif keys != rust[name]:
            errors.append(f"args mismatch for '{name}': frontend {sorted(keys)} vs backend {sorted(rust[name])}")
    for name in rust:
        if name not in used:
            errors.append(f"command '{name}' is never called by the frontend")

    # Events
    listened = set(re.findall(r'\bon(?:<[^>]*>)?\("([\w-]+)"', sync))
    for ev in sorted(listened):
        if not re.search(r'emit\(\s*"' + re.escape(ev) + '"', core_src):
            errors.append(f"frontend listens for event '{ev}' but the core never emits it")

    print(f"commands: backend={len(rust)} registered={len(registered)} frontend-used={len(used)}; events listened={len(listened)}")
    for e in errors:
        print("MISMATCH:", e)
    print("API contract OK" if not errors else f"{len(errors)} problem(s)")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
