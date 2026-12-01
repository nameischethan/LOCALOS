import { ArrowLeft, Download, File, Folder, FolderOpen, FolderPlus, StopCircle } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { DevicePicker } from "../components/DevicePicker";
import { Badge, Button, Card, EmptyState, ErrorNote, PageHeader, Spinner, Toggle, cx } from "../components/ui";
import { errorText } from "../services/actions";
import { api } from "../services/api";
import { pickFiles, pickFolder } from "../services/dialogs";
import { toast, useStore } from "../store";
import type { ShareEntry, ShareInfo, ShareRecord } from "../types";
import { formatBytes, joinRel, parentRel } from "../utils/format";

export function SharesPage() {
  const [tab, setTab] = useState<"mine" | "others">("mine");
  return (
    <>
      <PageHeader title="Shared Resources" subtitle="Share specific files or folders with specific devices. Sharing is read-only and you can stop at any time." />
      <div className="mb-5 flex gap-1.5">
        {(["mine", "others"] as const).map((t) => (
          <button key={t} onClick={() => setTab(t)} className={cx("rounded-full px-3.5 py-1.5 text-sm", tab === t ? "bg-accent-soft text-accent" : "text-ink-dim hover:bg-white/5")}>
            {t === "mine" ? "My shares" : "From other devices"}
          </button>
        ))}
      </div>
      {tab === "mine" ? <MyShares /> : <RemoteShares />}
    </>
  );
}

function MyShares() {
  const tick = useStore((s) => s.sharesTick);
  const peers = useStore((s) => s.peers);
  const [shares, setShares] = useState<ShareRecord[] | null>(null);
  const connected = peers.filter((p) => p.status === "connected");

  useEffect(() => {
    api.listShares().then(setShares).catch((e) => toast("error", errorText(e)));
  }, [tick]);

  async function add(path: string | null) {
    if (!path) return;
    try {
      await api.addShare(path);
      toast("success", "Shared — now choose which devices can see it");
    } catch (e) {
      toast("error", errorText(e));
    }
  }

  async function setAccess(share: ShareRecord, peerId: string, allowed: boolean) {
    const next = allowed ? [...share.allowedPeers, peerId] : share.allowedPeers.filter((p) => p !== peerId);
    try {
      await api.setSharePeers(share.id, next);
    } catch (e) {
      toast("error", errorText(e));
    }
  }

  async function stop(share: ShareRecord) {
    try {
      await api.removeShare(share.id);
      toast("info", `Stopped sharing ${share.name}`);
    } catch (e) {
      toast("error", errorText(e));
    }
  }

  return (
    <>
      <div className="mb-4 flex gap-2">
        <Button icon={<FolderPlus className="h-4 w-4" />} onClick={async () => add(await pickFolder("Choose a folder to share"))}>Share a folder</Button>
        <Button icon={<File className="h-4 w-4" />} onClick={async () => add((await pickFiles())[0] ?? null)}>Share a file</Button>
      </div>
      {shares === null ? (
        <Spinner label="Loading…" />
      ) : shares.length === 0 ? (
        <EmptyState icon={<FolderOpen className="h-8 w-8" />} title="You aren't sharing anything" text="Nothing on this computer is visible to other devices unless you add it here." />
      ) : (
        <div className="space-y-3">
          {shares.map((s) => (
            <Card key={s.id} className="space-y-3">
              <div className="flex items-start gap-3">
                {s.isDir ? <Folder className="mt-0.5 h-5 w-5 text-accent" /> : <File className="mt-0.5 h-5 w-5 text-accent" />}
                <div className="min-w-0 flex-1">
                  <div className="font-medium">{s.name}</div>
                  <div className="truncate font-mono text-xs text-ink-faint">{s.path}</div>
                </div>
                <Badge tone={s.allowedPeers.length ? "ok" : "neutral"}>{s.allowedPeers.length ? `${s.allowedPeers.length} device${s.allowedPeers.length === 1 ? "" : "s"} can access` : "Visible to nobody"}</Badge>
                <Button variant="danger" size="sm" icon={<StopCircle className="h-3.5 w-3.5" />} onClick={() => stop(s)}>Stop sharing</Button>
              </div>
              {connected.length === 0 ? (
                <p className="text-xs text-ink-faint">Connect to a device to grant it access.</p>
              ) : (
                <div className="flex flex-wrap gap-x-6 gap-y-2 border-t border-line pt-3">
                  {connected.map((p) => (
                    <label key={p.id} className="flex items-center gap-2 text-sm text-ink-dim">
                      <Toggle label={`Allow ${p.name}`} checked={s.allowedPeers.includes(p.id)} onChange={(v) => void setAccess(s, p.id, v)} />
                      {p.name}
                    </label>
                  ))}
                </div>
              )}
            </Card>
          ))}
        </div>
      )}
    </>
  );
}

function RemoteShares() {
  const [peerId, setPeerId] = useState<string | null>(null);
  const [shares, setShares] = useState<ShareInfo[] | null>(null);
  const [share, setShare] = useState<ShareInfo | null>(null);
  const [path, setPath] = useState("");
  const [entries, setEntries] = useState<ShareEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async (peer: string, s: ShareInfo, rel: string) => {
    setError(null);
    setEntries(null);
    try {
      setEntries(await api.browseRemote(peer, s.id, rel));
    } catch (e) {
      setError(errorText(e));
      setEntries([]);
    }
  }, []);

  async function pick(id: string) {
    setPeerId(id);
    setShare(null);
    setEntries(null);
    setPath("");
    setError(null);
    setShares(null);
    try {
      setShares(await api.listRemoteShares(id));
    } catch (e) {
      setError(errorText(e));
      setShares([]);
    }
  }

  async function open(s: ShareInfo) {
    setShare(s);
    setPath("");
    if (!peerId) return;
    if (s.isDir) await load(peerId, s, "");
  }

  async function download(rel: string) {
    if (!peerId || !share) return;
    try {
      await api.downloadRemote(peerId, share.id, rel);
      toast("info", "Download started — see File Transfer for progress");
    } catch (e) {
      toast("error", errorText(e));
    }
  }

  function go(rel: string) {
    setPath(rel);
    if (peerId && share) void load(peerId, share, rel);
  }

  return (
    <div className="space-y-4">
      <DevicePicker value={peerId} onChange={(id) => void pick(id)} />
      {error && <ErrorNote>{error}</ErrorNote>}
      {peerId && shares === null && <Spinner label="Asking the device…" />}
      {peerId && shares && !share && (
        shares.length === 0 && !error ? (
          <EmptyState icon={<FolderOpen className="h-8 w-8" />} title="Nothing shared with you" text="This device hasn't shared anything with you. Ask its owner to share and allow your device." />
        ) : (
          <div className="grid grid-cols-2 gap-3">
            {shares.map((s) => (
              <button key={s.id} onClick={() => void open(s)} className="flex items-center gap-3 rounded-xl border border-line bg-surface p-4 text-left hover:bg-raised">
                {s.isDir ? <Folder className="h-5 w-5 text-accent" /> : <File className="h-5 w-5 text-accent" />}
                <span className="truncate font-medium">{s.name}</span>
              </button>
            ))}
          </div>
        )
      )}
      {share && !share.isDir && (
        <Card className="flex items-center gap-3">
          <File className="h-5 w-5 text-accent" />
          <span className="flex-1 font-medium">{share.name}</span>
          <Button variant="ghost" size="sm" onClick={() => setShare(null)}>Back</Button>
          <Button variant="primary" size="sm" icon={<Download className="h-3.5 w-3.5" />} onClick={() => download("")}>Download</Button>
        </Card>
      )}
      {share?.isDir && (
        <Card className="!p-0">
          <div className="flex items-center gap-2 border-b border-line px-4 py-3 text-sm">
            <Button variant="ghost" size="sm" icon={<ArrowLeft className="h-3.5 w-3.5" />} onClick={() => (path ? go(parentRel(path)) : setShare(null))}>Back</Button>
            <span className="font-mono text-xs text-ink-dim">{share.name}/{path}</span>
          </div>
          {entries === null ? (
            <div className="p-4"><Spinner label="Loading…" /></div>
          ) : entries.length === 0 ? (
            <p className="p-6 text-center text-ink-faint">This folder is empty.</p>
          ) : (
            <ul className="divide-y divide-line">
              {entries.map((e) => (
                <li key={e.name} className="flex items-center gap-3 px-4 py-2.5 text-sm">
                  {e.isDir ? <Folder className="h-4 w-4 text-accent" /> : <File className="h-4 w-4 text-ink-dim" />}
                  {e.isDir ? (
                    <button className="flex-1 truncate text-left hover:underline" onClick={() => go(joinRel(path, e.name))}>{e.name}</button>
                  ) : (
                    <span className="flex-1 truncate">{e.name}</span>
                  )}
                  {!e.isDir && <span className="text-xs text-ink-faint">{formatBytes(e.size)}</span>}
                  {!e.isDir && <Button size="sm" variant="ghost" icon={<Download className="h-3.5 w-3.5" />} onClick={() => download(joinRel(path, e.name))}>Download</Button>}
                </li>
              ))}
            </ul>
          )}
        </Card>
      )}
    </div>
  );
}
