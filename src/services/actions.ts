import { store, toast } from "../store";
import type { Settings } from "../types";
import { api } from "./api";

/** Save a partial settings change; the backend validates and returns the stored value. */
export async function patchSettings(patch: Partial<Settings>): Promise<boolean> {
  const current = store.get().settings;
  if (!current) return false;
  try {
    const next = await api.updateSettings({ ...current, ...patch });
    store.set({ settings: next });
    return true;
  } catch (e) {
    toast("error", e instanceof Error ? e.message : String(e));
    return false;
  }
}

export function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}
