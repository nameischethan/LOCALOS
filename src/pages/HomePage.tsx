import { Globe, Radar, Send, Wifi, WifiOff } from "lucide-react";
import { TransferRow } from "../components/TransferRow";
import { Badge, Button, Card, Dot, EmptyState, PageHeader } from "../components/ui";
import { navigate, useStore } from "../store";

const NETWORK_TEXT = {
  no_lan: { tone: "bad" as const, title: "No local network", text: "This computer isn't connected to a Wi-Fi or Ethernet network. Nearby devices can't be reached until it is." },
  lan_no_devices: { tone: "warn" as const, title: "Network connected, no devices nearby", text: "You're on a network but no other LOCAL OS device is online. Open LOCAL OS on another device on the same network." },
  lan_with_devices: { tone: "ok" as const, title: "Network connected", text: "Nearby devices are reachable." },
};

export function HomePage() {
  const info = useStore((s) => s.info);
  const network = useStore((s) => s.network);
  const peers = useStore((s) => s.peers);
  const active = useStore((s) => s.active);
  const history = useStore((s) => s.history);
  const discoveryError = useStore((s) => s.discoveryError);

  const nearby = peers.filter((p) => p.status !== "offline").length;
  const activeList = Object.values(active);
  const net = network ? NETWORK_TEXT[network.state] : null;

  return (
    <>
      <PageHeader title={`Welcome, ${info?.deviceName ?? "…"}`} subtitle="Your digital world shouldn't stop just because the internet stops." />

      <div className="grid grid-cols-3 gap-4">
        <Card>
          <div className="text-xs text-ink-faint">Nearby devices</div>
          <div className="mt-1 text-3xl font-semibold">{nearby}</div>
        </Card>
        <Card>
          <div className="text-xs text-ink-faint">Active transfers</div>
          <div className="mt-1 text-3xl font-semibold">{activeList.length}</div>
        </Card>
        <Card>
          <div className="text-xs text-ink-faint">Device discovery</div>
          <div className="mt-2 flex items-center gap-2 font-medium">
            <Dot tone={info?.discoveryActive ? "ok" : "idle"} />
            {info?.discoveryActive ? "Searching" : "Off"}
          </div>
        </Card>
      </div>

      <div className="mt-4 grid grid-cols-[1.4fr_1fr] gap-4">
        <Card>
          <div className="flex items-center gap-2 font-medium">
            {network?.hasLan ? <Wifi className="h-4 w-4 text-ok" /> : <WifiOff className="h-4 w-4 text-bad" />}
            {net?.title ?? "Checking network…"}
          </div>
          {net && <p className="mt-1 text-ink-dim">{net.text}</p>}
          <div className="mt-3 flex flex-wrap gap-2">
            <Badge tone={network?.hasLan ? "ok" : "bad"}>
              <Wifi className="h-3 w-3" /> Local network {network?.hasLan ? "available" : "unavailable"}
            </Badge>
            <Badge tone={network?.hasInternet ? "ok" : "neutral"}>
              <Globe className="h-3 w-3" /> Internet {network?.hasInternet ? "reachable" : "not reachable (not needed)"}
            </Badge>
          </div>
          {discoveryError && <p className="mt-3 text-sm text-warn">Automatic discovery problem: {discoveryError}. You can still connect by IP address.</p>}
        </Card>
        <Card>
          <div className="text-xs text-ink-faint">Connect to this device by IP</div>
          <div className="mt-2 space-y-1 font-mono text-sm">
            {info?.addresses.length ? info.addresses.map((a) => <div key={a}>{a}:{info.port}</div>) : <span className="text-ink-faint">No network address</span>}
          </div>
          <div className="mt-2 text-xs text-ink-faint">ID {info?.fingerprintShort}</div>
        </Card>
      </div>

      <div className="mt-6 flex gap-2">
        <Button variant="primary" icon={<Send className="h-4 w-4" />} onClick={() => navigate("transfer")}>Send files</Button>
        <Button icon={<Radar className="h-4 w-4" />} onClick={() => navigate("devices")}>Find nearby devices</Button>
      </div>

      <h2 className="mb-3 mt-8 text-sm font-medium text-ink-dim">Recent activity</h2>
      <div className="space-y-2">
        {[...activeList, ...history.slice(0, 5)].length === 0 ? (
          <EmptyState icon={<Send className="h-8 w-8" />} title="No transfers yet" text="Files you send or receive will appear here." />
        ) : (
          [...activeList, ...history.slice(0, 5)].map((t) => <TransferRow key={`${t.id}-${t.status}`} t={t} />)
        )}
      </div>
    </>
  );
}
