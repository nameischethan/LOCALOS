import { Check, ShieldCheck, X } from "lucide-react";
import { useState } from "react";
import { api } from "../services/api";
import { store, toast, useStore } from "../store";
import type { PairRequest, TransferRequest } from "../types";
import { deviceKindLabel, formatBytes, pluralize } from "../utils/format";
import { Button, Modal } from "./ui";

function CodeBox({ code }: { code: string }) {
  return (
    <div className="rounded-xl border border-line bg-raised py-4 text-center font-mono text-3xl tracking-[0.25em]" aria-label="Verification code">
      {code}
    </div>
  );
}

async function answer(id: string, accept: boolean) {
  try {
    await api.respondPrompt(id, accept);
  } catch (e) {
    toast("error", e instanceof Error ? e.message : String(e));
  }
}

/** Another device wants to connect to us. Shown until the user decides (or it times out). */
function IncomingPair({ request }: { request: PairRequest }) {
  return (
    <Modal
      open
      title="Connection request"
      footer={
        <>
          <Button variant="danger" icon={<X className="h-4 w-4" />} onClick={() => answer(request.requestId, false)}>
            Decline
          </Button>
          <Button variant="primary" icon={<Check className="h-4 w-4" />} onClick={() => answer(request.requestId, true)}>
            Accept
          </Button>
        </>
      }
    >
      <p className="text-ink-dim">
        <span className="font-medium text-ink">{request.name}</span> ({deviceKindLabel(request.kind)}) wants to connect to this device.
      </p>
      <CodeBox code={request.code} />
      <p className="flex gap-2 text-xs text-ink-faint">
        <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0" />
        Only accept if the same code is shown on the other device. Accepting lets it send you files (you still approve each one) and
        see only what you choose to share.
      </p>
    </Modal>
  );
}

/** We asked another device to connect and are waiting for its owner. */
function WaitingForPair() {
  const waiting = useStore((s) => s.pairWaiting);
  return (
    <Modal open={waiting !== null} title="Waiting for approval">
      {waiting && (
        <>
          <p className="text-ink-dim">
            Asking <span className="font-medium text-ink">{waiting.name}</span> to accept. Check that this code matches theirs:
          </p>
          <CodeBox code={waiting.code} />
          <p className="text-xs text-ink-faint">This closes automatically when they accept, decline, or after 90 seconds.</p>
        </>
      )}
    </Modal>
  );
}

function IncomingTransfer({ request }: { request: TransferRequest }) {
  const [busy, setBusy] = useState(false);
  return (
    <Modal
      open
      title="Incoming files"
      footer={
        <>
          <Button
            variant="danger"
            disabled={busy}
            onClick={() => {
              setBusy(true);
              void answer(request.transferId, false);
            }}
          >
            Decline
          </Button>
          <Button
            variant="primary"
            disabled={busy}
            onClick={() => {
              setBusy(true);
              void answer(request.transferId, true);
            }}
          >
            Accept & save
          </Button>
        </>
      }
    >
      <p className="text-ink-dim">
        <span className="font-medium text-ink">{request.peerName}</span> wants to send you{" "}
        <span className="font-medium text-ink">{pluralize(request.fileCount, "file")}</span> ({formatBytes(request.totalBytes)}).
      </p>
      <ul className="max-h-32 space-y-1 overflow-auto rounded-lg bg-raised p-3 font-mono text-xs text-ink-dim">
        {request.preview.map((p) => (
          <li key={p} className="truncate">
            {p}
          </li>
        ))}
        {request.fileCount > request.preview.length && <li>…and {request.fileCount - request.preview.length} more</li>}
      </ul>
      <p className="text-xs text-ink-faint">
        Saved to <span className="font-mono">{request.destination}</span>. Existing files are never overwritten.
      </p>
    </Modal>
  );
}

export function Dialogs() {
  const pairRequests = useStore((s) => s.pairRequests);
  const transferRequests = useStore((s) => s.transferRequests);
  // One dialog at a time; the rest queue behind it.
  const pair = pairRequests[0];
  const transfer = transferRequests[0];
  return (
    <>
      {pair && <IncomingPair key={pair.requestId} request={pair} />}
      {!pair && transfer && <IncomingTransfer key={transfer.transferId} request={transfer} />}
      <WaitingForPair />
    </>
  );
}

export function dismissAllPrompts() {
  store.set({ pairRequests: [], transferRequests: [] });
}
