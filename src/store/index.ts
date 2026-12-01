import { useSyncExternalStore } from "react";
import { createStore } from "./createStore";
import type {
  AppInfo,
  NetworkStatus,
  PageId,
  PairRequest,
  PairWaiting,
  PeerView,
  Settings,
  Toast,
  TransferRequest,
  TransferView,
} from "../types";

export interface AppState {
  ready: boolean;
  page: PageId;
  info: AppInfo | null;
  settings: Settings | null;
  peers: PeerView[];
  network: NetworkStatus | null;
  /** Transfers currently waiting or running, by id. */
  active: Record<string, TransferView>;
  history: TransferView[];
  pairRequests: PairRequest[];
  transferRequests: TransferRequest[];
  pairWaiting: PairWaiting | null;
  discoveryError: string | null;
  toasts: Toast[];
  /** Counters that pages watch to reload their own data. */
  clipboardTick: number;
  sharesTick: number;
}

export const store = createStore<AppState>({
  ready: false,
  page: "home",
  info: null,
  settings: null,
  peers: [],
  network: null,
  active: {},
  history: [],
  pairRequests: [],
  transferRequests: [],
  pairWaiting: null,
  discoveryError: null,
  toasts: [],
  clipboardTick: 0,
  sharesTick: 0,
});

/** Select a single field. Selectors must return stable references (no new objects). */
export function useStore<T>(selector: (s: AppState) => T): T {
  return useSyncExternalStore(store.subscribe, () => selector(store.get()));
}

let toastId = 1;
export function toast(kind: Toast["kind"], text: string): void {
  const id = toastId++;
  store.set((s) => ({ toasts: [...s.toasts, { id, kind, text }] }));
  setTimeout(() => store.set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })), kind === "error" ? 7000 : 4000);
}

export function navigate(page: PageId): void {
  store.set({ page });
}
