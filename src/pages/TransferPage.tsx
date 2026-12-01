import { File, FolderPlus, Send, X } from "lucide-react";
import { useState } from "react";
import { DevicePicker } from "../components/DevicePicker";
import { TransferRow } from "../components/TransferRow";
import { Button, Card, EmptyState, PageHeader } from "../components/ui";
import { errorText } from "../services/actions";
import { api } from "../services/api";
import { pickFiles, pickFolders } from "../services/dialogs";
import { toast, useStore } from "../store";
import type { PathInfo } from "../types";
import { formatBytes, pluralize } from "../utils/format";

export function TransferPage() {
  const active = useStore((s) => s.active);
  const history = useStore((s) => s.history);
  const [selection, setSelection] = useState<PathInfo[]>([]);
  const [target, setTarget] = useState<string | null>(null);
  const [sending, setSending] = useState(false);

  async function add(paths: string[]) {
    if (paths.length === 0) return;
    try {
      const infos = await api.describePaths(paths);
      setSelection((prev) => [...prev.filter((p) => !infos.some((i) => i.path === p.path)), ...infos]);
    } catch (e) {
      toast("error", errorText(e));
    }
  }

  async function send() {
    if (!target || selection.length === 0) return;
    setSending(true);
    try {
      await api.sendFiles(target, selection.map((s) => s.path));
      toast("info", "Waiting for the other device to accept…");
      setSelection([]);
    } catch (e) {
      toast("error", errorText(e));
    } finally {
      setSending(false);
    }
  }

  const totalBytes = selection.reduce((a, s) => a + s.size, 0);
  const totalFiles = selection.reduce((a, s) => a + s.fileCount, 0);
  const activeList = Object.values(active);
  const outgoing = activeList.filter((t) => t.direction === "send" || t.direction === "upload");
  const incoming = activeList.filter((t) => t.direction === "receive" || t.direction === "download");

  return (
    <>
      <PageHeader title="File Transfer" subtitle="Send files and folders directly to a nearby device. Nothing goes through the cloud." />
      <Card className="space-y-4">
        <div className="flex gap-2">
          <Button icon={<File className="h-4 w-4" />} onClick={async () => add(await pickFiles())}>Select files</Button>
          <Button icon={<FolderPlus className="h-4 w-4" />} onClick={async () => add(await pickFolders())}>Select folders</Button>
        </div>
        {selection.length > 0 && (
          <ul className="divide-y divide-line rounded-lg border border-line">
            {selection.map((s) => (
              <li key={s.path} className="flex items-center gap-3 px-3 py-2 text-sm">
                <span className="min-w-0 flex-1 truncate">{s.name}{s.isDir ? "/" : ""}</span>
                <span className="text-xs text-ink-faint">{s.isDir ? `${pluralize(s.fileCount, "file")} · ` : ""}{formatBytes(s.size)}</span>
                <button aria-label={`Remove ${s.name}`} className="text-ink-faint hover:text-ink" onClick={() => setSelection((p) => p.filter((x) => x.path !== s.path))}>
                  <X className="h-4 w-4" />
                </button>
              </li>
            ))}
          </ul>
        )}
        <div>
          <div className="mb-2 text-xs text-ink-faint">Send to</div>
          <DevicePicker value={target} onChange={setTarget} />
        </div>
        <div className="flex items-center justify-between">
          <span className="text-sm text-ink-dim">{selection.length ? `${pluralize(totalFiles, "file")} · ${formatBytes(totalBytes)}` : "Nothing selected"}</span>
          <Button variant="primary" icon={<Send className="h-4 w-4" />} busy={sending} disabled={!target || selection.length === 0} onClick={send}>Send</Button>
        </div>
      </Card>

      <Section title="Outgoing" items={outgoing} empty="No outgoing transfers" />
      <Section title="Incoming" items={incoming} empty="No incoming transfers" />
      <Section title="Recent" items={history.slice(0, 6)} empty="No history yet" />
    </>
  );
}

function Section({ title, items, empty }: { title: string; items: import("../types").TransferView[]; empty: string }) {
  return (
    <>
      <h2 className="mb-3 mt-8 text-sm font-medium text-ink-dim">{title}</h2>
      {items.length === 0 ? <EmptyState icon={<Send className="h-6 w-6" />} title={empty} /> : <div className="space-y-2">{items.map((t) => <TransferRow key={`${t.id}-${t.status}`} t={t} />)}</div>}
    </>
  );
}
