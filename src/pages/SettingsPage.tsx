import { useEffect, useState, type ReactNode } from "react";
import { Button, Card, ErrorNote, PageHeader, Toggle, cx, inputClass } from "../components/ui";
import { errorText } from "../services/actions";
import { api } from "../services/api";
import { pickFolder } from "../services/dialogs";
import { store, toast, useStore } from "../store";
import type { AiStatus, Settings } from "../types";

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <Card className="mb-4 space-y-4">
      <h2 className="font-medium">{title}</h2>
      {children}
    </Card>
  );
}

function Row({ title, text, children }: { title: string; text?: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-6">
      <div>
        <div className="text-sm">{title}</div>
        {text && <div className="text-xs text-ink-faint">{text}</div>}
      </div>
      {children}
    </div>
  );
}

export function SettingsPage() {
  const saved = useStore((s) => s.settings);
  const info = useStore((s) => s.info);
  const [draft, setDraft] = useState<Settings | null>(saved);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [ai, setAi] = useState<AiStatus | null>(null);

  useEffect(() => {
    api.aiStatus().then(setAi).catch(() => setAi(null));
  }, []);

  if (!draft || !saved) return null;
  const dirty = JSON.stringify(draft) !== JSON.stringify(saved);
  const set = <K extends keyof Settings>(key: K, value: Settings[K]) => setDraft({ ...draft, [key]: value });

  async function save() {
    if (!draft) return;
    setSaving(true);
    setError(null);
    try {
      const next = await api.updateSettings(draft);
      store.set({ settings: next });
      setDraft(next);
      toast("success", "Settings saved");
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSaving(false);
    }
  }

  async function chooseFolder() {
    const dir = await pickFolder("Choose where received files are saved");
    if (dir) set("downloadDir", dir);
  }

  return (
    <>
      <PageHeader
        title="Settings"
        actions={
          <>
            {dirty && <Button variant="ghost" onClick={() => setDraft(saved)}>Discard</Button>}
            <Button variant="primary" busy={saving} disabled={!dirty} onClick={save}>Save changes</Button>
          </>
        }
      />
      {error && <div className="mb-4"><ErrorNote>{error}</ErrorNote></div>}

      <Section title="This device">
        <label className="block space-y-1">
          <span className="text-xs text-ink-faint">Device name (shown to nearby devices)</span>
          <input className={inputClass} value={draft.deviceName} maxLength={64} onChange={(e) => set("deviceName", e.target.value)} />
        </label>
        <label className="block space-y-1">
          <span className="text-xs text-ink-faint">Save received files to</span>
          <div className="flex gap-2">
            <input className={cx(inputClass, "font-mono text-xs")} value={draft.downloadDir} onChange={(e) => set("downloadDir", e.target.value)} />
            <Button onClick={chooseFolder}>Browse…</Button>
          </div>
        </label>
        <div className="text-xs text-ink-faint">Device ID {info?.fingerprintShort} · {info?.platform} · LOCAL OS {info?.version}</div>
      </Section>

      <Section title="Network">
        <Row title="Be discoverable" text="Let nearby LOCAL OS devices see this device. Turn off to stay hidden (you can still connect by IP).">
          <Toggle label="Discoverable" checked={draft.discoverable} onChange={(v) => set("discoverable", v)} />
        </Row>
        <Row title="Look for devices when the app starts">
          <Toggle label="Discover on launch" checked={draft.discoverOnLaunch} onChange={(v) => set("discoverOnLaunch", v)} />
        </Row>
      </Section>

      <Section title="Privacy">
        <Row title="Hide device type" text="Don't announce whether this is a Mac, Windows or Linux computer.">
          <Toggle label="Hide device type" checked={draft.hideDeviceKind} onChange={(v) => set("hideDeviceKind", v)} />
        </Row>
        <Row title="Keep text previews in clipboard activity" text="Off by default: only the length of synced text is recorded.">
          <Toggle label="Clipboard previews" checked={draft.clipboardLogPreviews} onChange={(v) => set("clipboardLogPreviews", v)} />
        </Row>
      </Section>

      <Section title="Ghost Clipboard permissions">
        <Row title="Clipboard sync" text="Manage per-device sync on the Ghost Clipboard screen.">
          <Toggle label="Clipboard sync" checked={draft.clipboardEnabled} onChange={(v) => set("clipboardEnabled", v)} />
        </Row>
        <Row title="Send my clipboard">
          <Toggle label="Send" checked={draft.clipboardSend} disabled={!draft.clipboardEnabled} onChange={(v) => set("clipboardSend", v)} />
        </Row>
        <Row title="Accept incoming clipboard">
          <Toggle label="Receive" checked={draft.clipboardReceive} disabled={!draft.clipboardEnabled} onChange={(v) => set("clipboardReceive", v)} />
        </Row>
      </Section>

      <Section title="Appearance">
        <Row title="Theme">
          <div className="flex gap-1.5">
            {(["dark", "light"] as const).map((t) => (
              <button key={t} onClick={() => set("theme", t)} className={cx("rounded-lg px-3 py-1.5 text-sm capitalize", draft.theme === t ? "bg-accent-soft text-accent" : "bg-raised text-ink-dim")}>{t}</button>
            ))}
          </div>
        </Row>
      </Section>

      <Section title="Local AI">
        <p className="text-xs text-ink-faint">Uses Ollama running on this computer. Document text is never sent anywhere else, and addresses other than localhost are refused.</p>
        <label className="block space-y-1">
          <span className="text-xs text-ink-faint">Ollama address</span>
          <input className={inputClass} value={draft.ollamaUrl} onChange={(e) => set("ollamaUrl", e.target.value)} />
        </label>
        <label className="block space-y-1">
          <span className="text-xs text-ink-faint">Model {ai?.models.length ? "" : "(none detected)"}</span>
          {ai?.models.length ? (
            <select className={inputClass} value={draft.ollamaModel} onChange={(e) => set("ollamaModel", e.target.value)}>
              <option value="">First available</option>
              {ai.models.map((m) => <option key={m} value={m}>{m}</option>)}
            </select>
          ) : (
            <input className={inputClass} value={draft.ollamaModel} placeholder="e.g. llama3.2" onChange={(e) => set("ollamaModel", e.target.value)} />
          )}
        </label>
        <div className="text-xs text-ink-dim">{ai?.message}</div>
      </Section>
    </>
  );
}
