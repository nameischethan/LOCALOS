// Keeps the UI store in step with the Rust backend: initial load + live events.
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api } from "./api";
import { store, toast } from "../store";
import type { PairRequest, PairWaiting, TransferRequest, TransferView } from "../types";

async function safe<T>(label: string, task: Promise<T>): Promise<T | undefined> {
  try {
    return await task;
  } catch (e) {
    console.error(`${label} failed`, e);
    return undefined;
  }
}

const refreshInfo = async () => {
  const info = await safe("app_info", api.appInfo());
  if (info) store.set({ info });
};
const refreshSettings = async () => {
  const settings = await safe("get_settings", api.getSettings());
  if (settings) store.set({ settings });
};
const refreshPeers = async () => {
  const peers = await safe("list_peers", api.listPeers());
  if (peers) store.set({ peers });
};
const refreshNetwork = async () => {
  const network = await safe("network_status", api.networkStatus());
  if (network) store.set({ network });
};
const refreshHistory = async () => {
  const history = await safe("transfer_history", api.transferHistory(200));
  if (history) store.set({ history });
};
const refreshActive = async () => {
  const list = await safe("active_transfers", api.activeTransfers());
  if (list) store.set({ active: Object.fromEntries(list.map((t) => [t.id, t])) });
};

export async function startSync(): Promise<() => void> {
  const unlisten: UnlistenFn[] = [];
  const on = async <T>(event: string, handler: (payload: T) => void) => {
    unlisten.push(await listen<T>(event, (e) => handler(e.payload)));
  };

  // Subscribe first so no event is missed while the initial data loads.
  await on("devices-changed", () => {
    void refreshPeers();
    void refreshInfo();
  });
  await on("settings-changed", () => void refreshSettings());
  await on("history-changed", () => void refreshHistory());
  await on("shares-changed", () => store.set((s) => ({ sharesTick: s.sharesTick + 1 })));
  await on("clipboard-activity", () => store.set((s) => ({ clipboardTick: s.clipboardTick + 1 })));
  await on<{ peerName: string; message: string }>("clipboard-error", (p) =>
    toast("error", `Clipboard to ${p.peerName}: ${p.message}`),
  );
  await on<{ message: string }>("discovery-error", (p) => store.set({ discoveryError: p.message }));

  await on<TransferView>("transfer-update", (t) => {
    store.set((s) => {
      const active = { ...s.active };
      if (t.status === "waiting" || t.status === "active") active[t.id] = t;
      else delete active[t.id];
      return { active };
    });
  });

  await on<PairRequest>("pair-request", (r) =>
    store.set((s) => ({ pairRequests: [...s.pairRequests.filter((x) => x.requestId !== r.requestId), r] })),
  );
  await on<{ requestId: string }>("pair-resolved", (p) =>
    store.set((s) => ({ pairRequests: s.pairRequests.filter((x) => x.requestId !== p.requestId) })),
  );
  await on<PairWaiting>("pair-waiting", (w) => store.set({ pairWaiting: w }));
  await on("pair-finished", () => store.set({ pairWaiting: null }));

  await on<TransferRequest>("transfer-request", (r) =>
    store.set((s) => ({ transferRequests: [...s.transferRequests.filter((x) => x.transferId !== r.transferId), r] })),
  );
  await on<{ transferId: string }>("transfer-request-closed", (p) =>
    store.set((s) => ({ transferRequests: s.transferRequests.filter((x) => x.transferId !== p.transferId) })),
  );

  await Promise.all([refreshInfo(), refreshSettings(), refreshPeers(), refreshNetwork(), refreshHistory(), refreshActive()]);
  store.set({ ready: true });

  // Safety net for state that changes without an event (Wi-Fi switching, devices
  // that vanish silently).
  const timer = window.setInterval(() => {
    void refreshNetwork();
    void refreshPeers();
  }, 5000);

  return () => {
    window.clearInterval(timer);
    unlisten.forEach((u) => u());
  };
}
