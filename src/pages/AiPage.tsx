import { AlertTriangle, FileText, Plus, Send, Sparkles, Trash2 } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { Badge, Button, Card, EmptyState, PageHeader, Spinner, cx, inputClass } from "../components/ui";
import { errorText } from "../services/actions";
import { api } from "../services/api";
import { pickDocuments } from "../services/dialogs";
import { toast } from "../store";
import type { AiStatus, Answer, DocumentInfo } from "../types";
import { formatBytes } from "../utils/format";

interface Message {
  id: number;
  question: string;
  answer?: Answer;
  error?: string;
}

const SUGGESTIONS = ["Summarize this document", "What are the key points?", "What dates or deadlines are mentioned?"];

const KIND_BADGE = {
  document: { tone: "ok" as const, label: "Answered from your documents" },
  excerpts: { tone: "warn" as const, label: "Matching passages (no local model running)" },
  unsupported: { tone: "bad" as const, label: "Not found in your documents" },
};

export function AiPage() {
  const [status, setStatus] = useState<AiStatus | null>(null);
  const [docs, setDocs] = useState<DocumentInfo[]>([]);
  const [selected, setSelected] = useState<string[]>([]);
  const [messages, setMessages] = useState<Message[]>([]);
  const [question, setQuestion] = useState("");
  const [asking, setAsking] = useState(false);
  const nextId = useRef(1);
  const bottom = useRef<HTMLDivElement>(null);

  const refresh = useCallback(async () => {
    try {
      setDocs(await api.aiListDocuments());
      setStatus(await api.aiStatus());
    } catch (e) {
      toast("error", errorText(e));
    }
  }, []);
  useEffect(() => void refresh(), [refresh]);
  useEffect(() => bottom.current?.scrollIntoView({ behavior: "smooth" }), [messages]);

  async function addDocs() {
    const paths = await pickDocuments();
    if (paths.length === 0) return;
    try {
      const result = await api.aiAddDocuments(paths);
      result.errors.forEach((e) => toast("error", e));
      if (result.added.length) toast("success", `Added ${result.added.length} document${result.added.length === 1 ? "" : "s"} (kept on this computer)`);
      await refresh();
    } catch (e) {
      toast("error", errorText(e));
    }
  }

  async function remove(id: string) {
    await api.aiRemoveDocument(id).catch((e) => toast("error", errorText(e)));
    setSelected((s) => s.filter((x) => x !== id));
    await refresh();
  }

  async function ask(text: string) {
    const q = text.trim();
    if (!q || asking) return;
    const id = nextId.current++;
    setMessages((m) => [...m, { id, question: q }]);
    setQuestion("");
    setAsking(true);
    try {
      const answer = await api.aiAsk(q, selected);
      setMessages((m) => m.map((x) => (x.id === id ? { ...x, answer } : x)));
    } catch (e) {
      setMessages((m) => m.map((x) => (x.id === id ? { ...x, error: errorText(e) } : x)));
    } finally {
      setAsking(false);
      void api.aiStatus().then(setStatus).catch(() => undefined);
    }
  }

  const statusTone = status?.state === "ready" ? "ok" : "warn";
  return (
    <>
      <PageHeader
        title="Local AI"
        subtitle="Ask questions about your own documents. They never leave this computer."
        actions={<Button variant="primary" icon={<Plus className="h-4 w-4" />} onClick={addDocs}>Add documents</Button>}
      />
      <div className="mb-4 flex items-start gap-3 rounded-xl border border-line bg-surface px-4 py-3 text-sm">
        <Badge tone={statusTone}>{status?.state === "ready" ? "Model ready" : "No local model"}</Badge>
        <span className="text-ink-dim">{status?.message ?? "Checking…"}</span>
      </div>

      <div className="grid grid-cols-[260px_1fr] gap-4">
        <Card className="h-fit !p-3">
          <div className="mb-2 px-2 text-xs text-ink-faint">Documents {selected.length ? `· ${selected.length} selected` : "· all"}</div>
          {docs.length === 0 ? (
            <p className="px-2 py-4 text-sm text-ink-faint">Add PDF or text files to begin.</p>
          ) : (
            <ul className="space-y-1">
              {docs.map((d) => {
                const on = selected.includes(d.id);
                return (
                  <li key={d.id} className={cx("flex items-center gap-2 rounded-lg px-2 py-2", on ? "bg-accent-soft" : "hover:bg-white/5")}>
                    <button className="flex min-w-0 flex-1 items-center gap-2 text-left" onClick={() => setSelected((s) => (on ? s.filter((x) => x !== d.id) : [...s, d.id]))}>
                      <FileText className="h-4 w-4 shrink-0 text-ink-dim" />
                      <span className="min-w-0">
                        <span className="block truncate text-[13px]">{d.name}</span>
                        <span className="text-[11px] text-ink-faint">{d.kind.toUpperCase()} · {formatBytes(d.charCount)} text</span>
                      </span>
                    </button>
                    <button aria-label={`Remove ${d.name}`} className="text-ink-faint hover:text-bad" onClick={() => remove(d.id)}>
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </Card>

        <div className="flex min-h-[420px] flex-col">
          <div className="flex-1 space-y-4">
            {messages.length === 0 ? (
              <EmptyState
                icon={<Sparkles className="h-8 w-8" />}
                title={docs.length ? "Ask about your documents" : "Add a document first"}
                text={docs.length ? "Answers say whether they come from your documents. If the documents don't contain the answer, you'll be told rather than given a guess." : undefined}
                action={docs.length ? (
                  <div className="flex flex-wrap justify-center gap-2">
                    {SUGGESTIONS.map((s) => <button key={s} onClick={() => ask(s)} className="rounded-full border border-line bg-raised px-3 py-1.5 text-xs text-ink-dim hover:text-ink">{s}</button>)}
                  </div>
                ) : undefined}
              />
            ) : (
              messages.map((m) => (
                <div key={m.id} className="space-y-2">
                  <div className="ml-auto w-fit max-w-[80%] rounded-2xl rounded-br-sm bg-accent-strong px-4 py-2 text-white">{m.question}</div>
                  <Card className="max-w-[90%] !p-4">
                    {m.error ? (
                      <div className="flex gap-2 text-bad"><AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />{m.error}</div>
                    ) : !m.answer ? (
                      <Spinner label="Reading your documents…" />
                    ) : (
                      <div className="space-y-3">
                        <Badge tone={KIND_BADGE[m.answer.kind].tone}>{KIND_BADGE[m.answer.kind].label}</Badge>
                        <p className="whitespace-pre-wrap leading-relaxed">{m.answer.answer}</p>
                        {m.answer.sources.length > 0 && m.answer.kind === "document" && (
                          <details className="text-xs text-ink-faint">
                            <summary className="cursor-pointer">Sources ({m.answer.sources.length}){m.answer.model ? ` · ${m.answer.model}` : ""}</summary>
                            <ul className="mt-2 space-y-2">
                              {m.answer.sources.map((s, i) => <li key={i}><span className="font-medium text-ink-dim">{s.docName}</span>: {s.snippet}</li>)}
                            </ul>
                          </details>
                        )}
                      </div>
                    )}
                  </Card>
                </div>
              ))
            )}
            <div ref={bottom} />
          </div>
          <form className="mt-4 flex gap-2" onSubmit={(e) => { e.preventDefault(); void ask(question); }}>
            <input className={inputClass} placeholder={docs.length ? "Ask a question…" : "Add a document to ask questions"} value={question} disabled={docs.length === 0} onChange={(e) => setQuestion(e.target.value)} />
            <Button variant="primary" type="submit" busy={asking} disabled={!question.trim() || docs.length === 0} icon={<Send className="h-4 w-4" />}>Ask</Button>
          </form>
        </div>
      </div>
    </>
  );
}
