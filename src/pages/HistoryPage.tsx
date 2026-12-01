import { History, Trash2 } from "lucide-react";
import { useState } from "react";
import { TransferRow } from "../components/TransferRow";
import { Button, EmptyState, PageHeader, cx } from "../components/ui";
import { errorText } from "../services/actions";
import { api } from "../services/api";
import { toast, useStore } from "../store";

const FILTERS = [
  { id: "all", label: "All" },
  { id: "sent", label: "Sent" },
  { id: "received", label: "Received" },
  { id: "problems", label: "Failed / declined" },
] as const;

export function HistoryPage() {
  const history = useStore((s) => s.history);
  const [filter, setFilter] = useState<(typeof FILTERS)[number]["id"]>("all");

  const shown = history.filter((t) => {
    if (filter === "sent") return t.direction === "send" || t.direction === "upload";
    if (filter === "received") return t.direction === "receive" || t.direction === "download";
    if (filter === "problems") return t.status === "failed" || t.status === "rejected" || t.status === "cancelled";
    return true;
  });

  async function clear() {
    try {
      await api.clearHistory();
      toast("info", "History cleared");
    } catch (e) {
      toast("error", errorText(e));
    }
  }

  return (
    <>
      <PageHeader
        title="Transfer History"
        subtitle="Stored only on this device."
        actions={<Button variant="danger" icon={<Trash2 className="h-4 w-4" />} disabled={history.length === 0} onClick={clear}>Clear history</Button>}
      />
      <div className="mb-4 flex gap-1.5">
        {FILTERS.map((f) => (
          <button key={f.id} onClick={() => setFilter(f.id)} className={cx("rounded-full px-3 py-1 text-xs", filter === f.id ? "bg-accent-soft text-accent" : "text-ink-dim hover:bg-white/5")}>
            {f.label}
          </button>
        ))}
      </div>
      {shown.length === 0 ? (
        <EmptyState icon={<History className="h-8 w-8" />} title="Nothing here" text={filter === "all" ? "Completed, failed and cancelled transfers are listed here." : "No transfers match this filter."} />
      ) : (
        <div className="space-y-2">{shown.map((t) => <TransferRow key={`${t.id}-${t.status}-${t.startedAt}`} t={t} />)}</div>
      )}
    </>
  );
}
