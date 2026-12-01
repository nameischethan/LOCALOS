import { motion } from "framer-motion";
import { ClipboardCopy, FolderOpen, History, Home, Radar, Send, Settings, Sparkles, Target } from "lucide-react";
import type { ComponentType } from "react";
import { navigate, useStore } from "../store";
import type { PageId } from "../types";
import { cx, Dot } from "./ui";

const ITEMS: { id: PageId; label: string; icon: ComponentType<{ className?: string }> }[] = [
  { id: "home", label: "Home", icon: Home },
  { id: "devices", label: "Nearby Devices", icon: Radar },
  { id: "transfer", label: "File Transfer", icon: Send },
  { id: "clipboard", label: "Ghost Clipboard", icon: ClipboardCopy },
  { id: "drop", label: "Drop / Throw", icon: Target },
  { id: "ai", label: "Local AI", icon: Sparkles },
  { id: "shares", label: "Shared Resources", icon: FolderOpen },
  { id: "history", label: "Transfer History", icon: History },
  { id: "settings", label: "Settings", icon: Settings },
];

export function Sidebar() {
  const page = useStore((s) => s.page);
  const info = useStore((s) => s.info);
  const network = useStore((s) => s.network);
  const activeCount = useStore((s) => Object.keys(s.active).length);

  const tone = !network ? "idle" : network.state === "no_lan" ? "bad" : network.state === "lan_no_devices" ? "warn" : "ok";

  return (
    <aside className="flex w-60 shrink-0 flex-col border-r border-line bg-surface/60 px-3 py-4">
      <div className="mb-6 flex items-center gap-2.5 px-2">
        <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-accent-strong text-sm font-bold text-white">L</div>
        <div>
          <div className="text-sm font-semibold leading-tight">LOCAL OS</div>
          <div className="text-[11px] leading-tight text-ink-faint">The Internet Around You</div>
        </div>
      </div>

      <nav className="flex flex-1 flex-col gap-0.5" aria-label="Main">
        {ITEMS.map(({ id, label, icon: Icon }) => {
          const selected = page === id;
          return (
            <button
              key={id}
              onClick={() => navigate(id)}
              aria-current={selected ? "page" : undefined}
              className={cx(
                "relative flex items-center gap-3 rounded-lg px-3 py-2 text-left text-[13px] transition-colors",
                selected ? "text-ink" : "text-ink-dim hover:bg-white/5 hover:text-ink",
              )}
            >
              {selected && <motion.span layoutId="nav-active" className="absolute inset-0 rounded-lg bg-white/[0.07]" transition={{ duration: 0.18 }} />}
              <Icon className="relative h-4 w-4" />
              <span className="relative flex-1">{label}</span>
              {id === "transfer" && activeCount > 0 && (
                <span className="relative rounded-full bg-accent-strong px-1.5 text-[11px] font-medium text-white">{activeCount}</span>
              )}
            </button>
          );
        })}
      </nav>

      <div className="mt-4 rounded-xl border border-line bg-raised px-3 py-2.5 text-xs">
        <div className="truncate font-medium">{info?.deviceName ?? "…"}</div>
        <div className="mt-1 flex items-center gap-1.5 text-ink-faint">
          <Dot tone={tone} />
          {!network ? "Checking network…" : network.state === "no_lan" ? "Not on a network" : network.state === "lan_no_devices" ? "On network, no devices" : `${network.peersOnline} nearby`}
        </div>
      </div>
    </aside>
  );
}
