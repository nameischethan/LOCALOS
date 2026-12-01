import { useState } from "react";
import { api } from "../services/api";
import { toast } from "../store";
import { isValidPort, looksLikeIp } from "../utils/format";
import { Button, ErrorNote, Modal, inputClass } from "./ui";

/** Connect by IP address when automatic discovery is unavailable on this network. */
export function ManualConnect({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [ip, setIp] = useState("");
  const [port, setPort] = useState("47600");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const valid = looksLikeIp(ip) && isValidPort(port);

  async function submit() {
    setBusy(true);
    setError(null);
    try {
      await api.connectManual(ip.trim(), Number(port));
      toast("success", "Connected");
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal
      open={open}
      title="Connect by IP address"
      onClose={busy ? undefined : onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button variant="primary" busy={busy} disabled={!valid} onClick={submit}>
            Connect
          </Button>
        </>
      }
    >
      <p className="text-ink-dim">
        Use this if the other device doesn't show up automatically (some Wi-Fi networks block device discovery). Find its IP address on
        its Home screen. Both devices must be on the same network.
      </p>
      <div className="grid grid-cols-[1fr_96px] gap-3">
        <label className="space-y-1">
          <span className="text-xs text-ink-faint">IP address</span>
          <input className={inputClass} placeholder="192.168.1.20" value={ip} onChange={(e) => setIp(e.target.value)} autoFocus />
        </label>
        <label className="space-y-1">
          <span className="text-xs text-ink-faint">Port</span>
          <input className={inputClass} value={port} onChange={(e) => setPort(e.target.value)} inputMode="numeric" />
        </label>
      </div>
      {error && <ErrorNote>{error}</ErrorNote>}
    </Modal>
  );
}
