import { Link2, Radar, RefreshCw } from "lucide-react";
import { useState } from "react";
import { DeviceCard } from "../components/DeviceCard";
import { ManualConnect } from "../components/ManualConnect";
import { Button, EmptyState, PageHeader, Toggle } from "../components/ui";
import { api } from "../services/api";
import { errorText } from "../services/actions";
import { toast, useStore } from "../store";

export function DevicesPage() {
  const peers = useStore((s) => s.peers);
  const info = useStore((s) => s.info);
  const network = useStore((s) => s.network);
  const discoveryError = useStore((s) => s.discoveryError);
  const [manual, setManual] = useState(false);
  const [busy, setBusy] = useState(false);

  async function toggleDiscovery(enabled: boolean) {
    setBusy(true);
    try {
      await api.setDiscovery(enabled);
    } catch (e) {
      toast("error", errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const emptyText =
    network?.state === "no_lan"
      ? "This computer isn't on a local network. Connect to Wi-Fi or Ethernet."
      : "Open LOCAL OS on another device on the same Wi-Fi or Ethernet. If it still doesn't appear, your network may block discovery — use “Connect by IP”.";

  return (
    <>
      <PageHeader
        title="Nearby Devices"
        subtitle="Devices on your local network. Nothing is trusted until you approve it."
        actions={
          <>
            <div className="flex items-center gap-2 text-sm text-ink-dim">
              <RefreshCw className={`h-4 w-4 ${info?.discoveryActive ? "animate-spin [animation-duration:3s]" : ""}`} />
              Discovery
              <Toggle label="Device discovery" checked={info?.discoveryActive ?? false} disabled={busy} onChange={toggleDiscovery} />
            </div>
            <Button icon={<Link2 className="h-4 w-4" />} onClick={() => setManual(true)}>Connect by IP</Button>
          </>
        }
      />
      {discoveryError && <div className="mb-4 rounded-lg border border-warn/30 bg-warn/10 px-3 py-2 text-sm text-warn">Automatic discovery isn't working: {discoveryError}</div>}
      {peers.length === 0 ? (
        <EmptyState
          icon={<Radar className="h-9 w-9" />}
          title={info?.discoveryActive ? "Looking for devices…" : "Discovery is turned off"}
          text={info?.discoveryActive ? emptyText : "Turn discovery on to find nearby devices, or connect by IP address."}
        />
      ) : (
        <div className="grid grid-cols-1 gap-3 xl:grid-cols-2">
          {peers.map((p) => <DeviceCard key={p.id} peer={p} />)}
        </div>
      )}
      <ManualConnect open={manual} onClose={() => setManual(false)} />
    </>
  );
}
