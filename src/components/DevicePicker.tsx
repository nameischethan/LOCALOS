import { useStore } from "../store";
import { DeviceIcon } from "./DeviceIcon";
import { cx } from "./ui";

/** Choose one connected device. Only connected devices can receive anything. */
export function DevicePicker({ value, onChange }: { value: string | null; onChange: (id: string) => void }) {
  const peers = useStore((s) => s.peers);
  const connected = peers.filter((p) => p.status === "connected");
  if (connected.length === 0) {
    return <p className="text-sm text-ink-faint">No connected devices. Connect to a nearby device first (Nearby Devices).</p>;
  }
  return (
    <div className="flex flex-wrap gap-2">
      {connected.map((p) => (
        <button
          key={p.id}
          type="button"
          onClick={() => onChange(p.id)}
          className={cx(
            "flex items-center gap-2 rounded-lg border px-3 py-2 text-sm transition-colors",
            value === p.id ? "border-accent/60 bg-accent-soft text-ink" : "border-line bg-raised text-ink-dim hover:text-ink",
          )}
        >
          <DeviceIcon kind={p.kind} className="h-4 w-4" />
          {p.name}
        </button>
      ))}
    </div>
  );
}
