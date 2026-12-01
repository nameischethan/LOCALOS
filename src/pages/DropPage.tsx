import { getCurrentWebview } from "@tauri-apps/api/webview";
import { motion } from "framer-motion";
import { Target, UploadCloud } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { DeviceIcon } from "../components/DeviceIcon";
import { DevicePicker } from "../components/DevicePicker";
import { Button, EmptyState, Modal, PageHeader, cx } from "../components/ui";
import { errorText } from "../services/actions";
import { api } from "../services/api";
import { pickFiles } from "../services/dialogs";
import { toast, useStore } from "../store";
import type { PathInfo } from "../types";
import { toCssPoint } from "../utils/dropTarget";
import { formatBytes, pluralize } from "../utils/format";

/** Which device card is under a drag position (physical pixels from Tauri)? */
function peerUnder(position: { x: number; y: number }): string | null {
  const css = toCssPoint(position, window.devicePixelRatio);
  const el = document.elementFromPoint(css.x, css.y);
  const card = el?.closest<HTMLElement>("[data-peer-id]");
  return card?.dataset.peerId ?? null;
}

export function DropPage() {
  const peers = useStore((s) => s.peers);
  const connected = peers.filter((p) => p.status === "connected");
  const [hover, setHover] = useState<string | null>(null);
  const [dragging, setDragging] = useState(false);
  const [pending, setPending] = useState<{ infos: PathInfo[]; peerId: string | null } | null>(null);
  const [sending, setSending] = useState(false);
  const busy = useRef(false);

  async function stage(paths: string[], peerId: string | null) {
    if (paths.length === 0 || busy.current) return;
    try {
      const infos = await api.describePaths(paths);
      if (infos.length === 0) {
        toast("error", "Those items can't be sent (links and unreadable items are skipped).");
        return;
      }
      setPending({ infos, peerId });
    } catch (e) {
      toast("error", errorText(e));
    }
  }

  // Native drag & drop: the webview reports real file paths and a position.
  useEffect(() => {
    let off: (() => void) | undefined;
    let cancelled = false;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        const p = event.payload;
        if (p.type === "enter" || p.type === "over") {
          setDragging(true);
          setHover(peerUnder(p.position));
        } else if (p.type === "drop") {
          setDragging(false);
          setHover(null);
          void stage(p.paths, peerUnder(p.position));
        } else {
          setDragging(false);
          setHover(null);
        }
      })
      .then((fn) => {
        if (cancelled) fn();
        else off = fn;
      })
      .catch((e) => toast("error", `Drag and drop unavailable: ${errorText(e)}`));
    return () => {
      cancelled = true;
      off?.();
    };
  }, []);

  async function confirm() {
    if (!pending?.peerId) return;
    setSending(true);
    busy.current = true;
    try {
      await api.sendFiles(pending.peerId, pending.infos.map((i) => i.path));
      toast("info", "Sent — waiting for the other device to accept");
      setPending(null);
    } catch (e) {
      toast("error", errorText(e));
    } finally {
      setSending(false);
      busy.current = false;
    }
  }

  const target = pending?.peerId ? peers.find((p) => p.id === pending.peerId) : undefined;
  const totalBytes = pending?.infos.reduce((a, i) => a + i.size, 0) ?? 0;
  const totalFiles = pending?.infos.reduce((a, i) => a + i.fileCount, 0) ?? 0;

  return (
    <>
      <PageHeader
        title="Drop / Throw"
        subtitle="Drag files or folders onto a nearby device to send them."
        actions={<Button icon={<UploadCloud className="h-4 w-4" />} onClick={async () => stage(await pickFiles(), null)}>Choose files…</Button>}
      />
      {connected.length === 0 ? (
        <EmptyState icon={<Target className="h-9 w-9" />} title="No connected devices to throw to" text="Connect to a nearby device first (Nearby Devices), then drag files here." />
      ) : (
        <div className="grid grid-cols-2 gap-4 md:grid-cols-3">
          {connected.map((p) => (
            <motion.div
              key={p.id}
              data-peer-id={p.id}
              animate={{ scale: hover === p.id ? 1.04 : 1 }}
              transition={{ duration: 0.12 }}
              className={cx(
                "flex h-44 flex-col items-center justify-center gap-3 rounded-2xl border-2 border-dashed text-center transition-colors",
                hover === p.id ? "border-accent bg-accent-soft" : dragging ? "border-accent/40 bg-surface" : "border-line bg-surface",
              )}
            >
              <DeviceIcon kind={p.kind} className={cx("h-9 w-9", hover === p.id ? "text-accent" : "text-ink-dim")} />
              <div className="px-3 font-medium">{p.name}</div>
              <div className="text-xs text-ink-faint">{hover === p.id ? "Release to send" : "Drop files here"}</div>
            </motion.div>
          ))}
        </div>
      )}

      <Modal
        open={pending !== null}
        title={target ? `Send to ${target.name}?` : "Choose a device"}
        onClose={sending ? undefined : () => setPending(null)}
        footer={
          <>
            <Button variant="ghost" disabled={sending} onClick={() => setPending(null)}>Cancel</Button>
            <Button variant="primary" busy={sending} disabled={!pending?.peerId} onClick={confirm}>Send</Button>
          </>
        }
      >
        <ul className="max-h-40 space-y-1 overflow-auto rounded-lg bg-raised p-3 text-sm">
          {pending?.infos.map((i) => (
            <li key={i.path} className="flex justify-between gap-3">
              <span className="truncate">{i.name}{i.isDir ? "/" : ""}</span>
              <span className="shrink-0 text-xs text-ink-faint">{formatBytes(i.size)}</span>
            </li>
          ))}
        </ul>
        <p className="text-sm text-ink-dim">{pluralize(totalFiles, "file")} · {formatBytes(totalBytes)}. The other device must accept before anything is sent.</p>
        {!target && <DevicePicker value={pending?.peerId ?? null} onChange={(id) => setPending((p) => (p ? { ...p, peerId: id } : p))} />}
      </Modal>
    </>
  );
}
