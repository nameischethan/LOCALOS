import { ArrowDownToLine, ArrowUpFromLine, Check, X, AlertTriangle } from "lucide-react";
import type { TransferView } from "../types";
import { formatBytes, formatEta, formatSpeed, percent, pluralize, timeAgo } from "../utils/format";
import { api } from "../services/api";
import { toast } from "../store";
import { Badge, Button, ProgressBar } from "./ui";

const OUTGOING = new Set(["send", "upload"]);

const STATUS_BADGE = {
  waiting: { tone: "warn" as const, label: "Waiting for approval" },
  active: { tone: "accent" as const, label: "Transferring" },
  completed: { tone: "ok" as const, label: "Completed" },
  failed: { tone: "bad" as const, label: "Failed" },
  cancelled: { tone: "neutral" as const, label: "Cancelled" },
  rejected: { tone: "bad" as const, label: "Declined" },
};

export function TransferRow({ t }: { t: TransferView }) {
  const running = t.status === "active" || t.status === "waiting";
  const outgoing = OUTGOING.has(t.direction);
  const pct = percent(t.transferredBytes, t.totalBytes);
  const badge = STATUS_BADGE[t.status];

  async function cancel() {
    try {
      await api.cancelTransfer(t.id);
    } catch (e) {
      toast("error", e instanceof Error ? e.message : String(e));
    }
  }

  return (
    <div className="rounded-xl border border-line bg-surface p-4">
      <div className="flex items-center gap-3">
        <div className="flex h-9 w-9 items-center justify-center rounded-lg bg-white/5 text-ink-dim">
          {t.status === "completed" ? (
            <Check className="h-4 w-4 text-ok" />
          ) : t.status === "failed" || t.status === "rejected" ? (
            <AlertTriangle className="h-4 w-4 text-bad" />
          ) : outgoing ? (
            <ArrowUpFromLine className="h-4 w-4" />
          ) : (
            <ArrowDownToLine className="h-4 w-4" />
          )}
        </div>
        <div className="min-w-0 flex-1">
          <div className="truncate font-medium">{t.name}</div>
          <div className="text-xs text-ink-faint">
            {outgoing ? "To" : "From"} {t.peerName} · {pluralize(t.fileCount, "file")} · {formatBytes(t.totalBytes)}
            {!running && t.finishedAt ? ` · ${timeAgo(t.finishedAt)}` : ""}
          </div>
        </div>
        <Badge tone={badge.tone}>{badge.label}</Badge>
        {running && (
          <Button variant="ghost" size="sm" icon={<X className="h-3.5 w-3.5" />} onClick={cancel}>
            Cancel
          </Button>
        )}
      </div>
      {t.status === "active" && (
        <div className="mt-3 space-y-1.5">
          <ProgressBar value={pct} />
          <div className="flex justify-between text-xs text-ink-faint">
            <span className="truncate pr-3">{t.currentFile ?? ""}</span>
            <span className="shrink-0">
              {Math.round(pct)}% · {formatBytes(t.transferredBytes)} / {formatBytes(t.totalBytes)} · {formatSpeed(t.speedBps)} ·{" "}
              {formatEta(t.etaSecs)}
            </span>
          </div>
        </div>
      )}
      {t.error && t.status !== "completed" && <div className="mt-2 text-xs text-bad">{t.error}</div>}
    </div>
  );
}
