import { ClipboardCopy, Send } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { DeviceIcon } from "../components/DeviceIcon";
import { Badge, Button, Card, EmptyState, PageHeader, Toggle } from "../components/ui";
import { errorText, patchSettings } from "../services/actions";
import { api } from "../services/api";
import { toast, useStore } from "../store";
import type { ClipboardLogEntry } from "../types";
import { timeAgo } from "../utils/format";

export function ClipboardPage() {
  const settings = useStore((s) => s.settings);
  const peers = useStore((s) => s.peers);
  const tick = useStore((s) => s.clipboardTick);
  const [log, setLog] = useState<ClipboardLogEntry[]>([]);
  const [sendingTo, setSendingTo] = useState<string | null>(null);

  useEffect(() => {
    api.clipboardLog(30).then(setLog).catch((e) => toast("error", errorText(e)));
  }, [tick]);

  if (!settings) return null;
  const connected = peers.filter((p) => p.status === "connected");
  const enabled = settings.clipboardEnabled;

  async function toggleDevice(id: string, on: boolean) {
    try {
      await api.setClipboardDevice(id, on);
    } catch (e) {
      toast("error", errorText(e));
    }
  }

  async function sendNow(id: string) {
    setSendingTo(id);
    try {
      await api.pushClipboardNow(id);
      toast("success", "Clipboard sent");
    } catch (e) {
      toast("error", errorText(e));
    } finally {
      setSendingTo(null);
    }
  }

  return (
    <>
      <PageHeader title="Ghost Clipboard" subtitle="Copy on one device, paste on another. Text only, direct between your devices." />

      <Card className="space-y-4">
        <Row title="Clipboard sync" text="Master switch. Off means nothing is ever read from or written to your clipboard by LOCAL OS." control={
          <Toggle label="Clipboard sync" checked={enabled} onChange={(v) => void patchSettings({ clipboardEnabled: v })} />
        } />
        <Row title="Send my copies to chosen devices" text="New text you copy is sent only to devices you switch on below." control={
          <Toggle label="Send clipboard" checked={settings.clipboardSend} disabled={!enabled} onChange={(v) => void patchSettings({ clipboardSend: v })} />
        } />
        <Row title="Accept clipboard from chosen devices" text="Incoming text replaces your clipboard, only from devices you switch on below." control={
          <Toggle label="Receive clipboard" checked={settings.clipboardReceive} disabled={!enabled} onChange={(v) => void patchSettings({ clipboardReceive: v })} />
        } />
        <p className="text-xs text-ink-faint">
          Whatever was already on your clipboard when you turned sync on is not shared. Each device must switch sync on for the other.
          On Linux with Wayland, the system may block reading the clipboard while this window is in the background.
        </p>
      </Card>

      <h2 className="mb-3 mt-8 text-sm font-medium text-ink-dim">Devices</h2>
      {connected.length === 0 ? (
        <EmptyState icon={<ClipboardCopy className="h-8 w-8" />} title="No connected devices" text="Connect to a nearby device first, then choose whether to sync your clipboard with it." />
      ) : (
        <div className="space-y-2">
          {connected.map((p) => (
            <Card key={p.id} className="flex items-center gap-3 !p-4">
              <DeviceIcon kind={p.kind} className="h-5 w-5 text-accent" />
              <div className="min-w-0 flex-1">
                <div className="truncate font-medium">{p.name}</div>
                <div className="text-xs text-ink-faint">{p.clipboardSync ? "Syncing" : "Not syncing"}</div>
              </div>
              <Button size="sm" icon={<Send className="h-3.5 w-3.5" />} busy={sendingTo === p.id} disabled={!enabled || !p.clipboardSync} onClick={() => sendNow(p.id)}>
                Send clipboard now
              </Button>
              <Toggle label={`Sync with ${p.name}`} checked={p.clipboardSync} disabled={!enabled} onChange={(v) => void toggleDevice(p.id, v)} />
            </Card>
          ))}
        </div>
      )}

      <h2 className="mb-3 mt-8 text-sm font-medium text-ink-dim">Recent activity</h2>
      {log.length === 0 ? (
        <EmptyState icon={<ClipboardCopy className="h-6 w-6" />} title="No clipboard activity yet" />
      ) : (
        <Card className="divide-y divide-line !p-0">
          {log.map((e) => (
            <div key={e.id} className="flex items-center gap-3 px-4 py-3 text-sm">
              <Badge tone={e.direction === "sent" ? "accent" : "ok"}>{e.direction === "sent" ? "Sent" : "Received"}</Badge>
              <span className="min-w-0 flex-1 truncate">
                {e.direction === "sent" ? "to" : "from"} {e.peerName} · {e.length} characters{e.preview ? ` · “${e.preview}”` : ""}
              </span>
              <span className="text-xs text-ink-faint">{timeAgo(e.at)}</span>
            </div>
          ))}
        </Card>
      )}
    </>
  );
}

function Row({ title, text, control }: { title: string; text: string; control: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-6">
      <div>
        <div className="font-medium">{title}</div>
        <div className="text-sm text-ink-dim">{text}</div>
      </div>
      {control}
    </div>
  );
}
