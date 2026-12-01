import { Plug, Unplug, Trash2 } from "lucide-react";
import { useState, type ReactNode } from "react";
import { api } from "../services/api";
import { toast } from "../store";
import type { PeerView } from "../types";
import { deviceKindLabel, timeAgo } from "../utils/format";
import { DeviceIcon } from "./DeviceIcon";
import { Badge, Button, Card, Dot } from "./ui";

const STATUS = {
  connected: { label: "Connected", tone: "ok" as const },
  available: { label: "Available", tone: "accent" as const },
  offline: { label: "Offline", tone: "neutral" as const },
};

export function DeviceCard({ peer, extra }: { peer: PeerView; extra?: ReactNode }) {
  const [busy, setBusy] = useState<"connect" | "disconnect" | "forget" | null>(null);
  const status = STATUS[peer.status];

  async function run(kind: "connect" | "disconnect" | "forget") {
    setBusy(kind);
    try {
      if (kind === "connect") {
        await api.connectPeer(peer.id);
        toast("success", `Connected to ${peer.name}`);
      } else if (kind === "disconnect") {
        await api.disconnectPeer(peer.id);
        toast("info", `Disconnected from ${peer.name}`);
      } else {
        await api.forgetPeer(peer.id);
        toast("info", `Removed ${peer.name}`);
      }
    } catch (e) {
      toast("error", e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  }

  return (
    <Card className="flex flex-col gap-4">
      <div className="flex items-start gap-3">
        <div className="flex h-11 w-11 items-center justify-center rounded-xl bg-accent-soft text-accent">
          <DeviceIcon kind={peer.kind} className="h-5 w-5" />
        </div>
        <div className="min-w-0 flex-1">
          <div className="truncate font-medium">{peer.name}</div>
          <div className="text-xs text-ink-faint">
            {deviceKindLabel(peer.kind)} · {peer.addresses[0] ?? "address unknown"} · ID {peer.fingerprintShort}
          </div>
        </div>
        <Badge tone={status.tone}>
          <Dot tone={peer.status === "connected" ? "ok" : peer.status === "available" ? "warn" : "idle"} />
          {status.label}
        </Badge>
      </div>
      <div className="flex items-center justify-between gap-2">
        <span className="text-xs text-ink-faint">
          {peer.source === "mdns" ? "Found automatically" : peer.source === "manual" ? "Added by IP address" : "Known device"} ·
          seen {timeAgo(peer.lastSeen)}
        </span>
        <div className="flex gap-2">
          {extra}
          {peer.status === "available" && (
            <Button variant="primary" size="sm" icon={<Plug className="h-3.5 w-3.5" />} busy={busy === "connect"} onClick={() => run("connect")}>
              Connect
            </Button>
          )}
          {peer.trusted && (
            <Button size="sm" icon={<Unplug className="h-3.5 w-3.5" />} busy={busy === "disconnect"} onClick={() => run("disconnect")}>
              Disconnect
            </Button>
          )}
          {peer.status === "offline" && (
            <Button variant="ghost" size="sm" icon={<Trash2 className="h-3.5 w-3.5" />} busy={busy === "forget"} onClick={() => run("forget")}>
              Forget
            </Button>
          )}
        </div>
      </div>
    </Card>
  );
}
