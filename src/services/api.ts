// Every function here maps 1:1 to a Tauri command in src-tauri/src/commands.rs.
import { invoke } from "@tauri-apps/api/core";
import type {
  AddResult,
  AiStatus,
  Answer,
  AppInfo,
  ClipboardLogEntry,
  DocumentInfo,
  NetworkStatus,
  PathInfo,
  PeerView,
  Settings,
  ShareEntry,
  ShareInfo,
  ShareRecord,
  TransferView,
} from "../types";

/** True when running inside the desktop shell (the backend only exists there). */
export const isDesktopApp = (): boolean => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (e) {
    // Backend errors arrive as plain strings.
    throw new Error(typeof e === "string" ? e : e instanceof Error ? e.message : "Unexpected error");
  }
}

export const api = {
  appInfo: () => call<AppInfo>("app_info"),
  getSettings: () => call<Settings>("get_settings"),
  updateSettings: (settings: Settings) => call<Settings>("update_settings", { settings }),
  networkStatus: () => call<NetworkStatus>("network_status"),
  setDiscovery: (enabled: boolean) => call<void>("set_discovery", { enabled }),

  listPeers: () => call<PeerView[]>("list_peers"),
  connectPeer: (id: string) => call<void>("connect_peer", { id }),
  connectManual: (ip: string, port: number) => call<string>("connect_manual", { ip, port }),
  disconnectPeer: (id: string) => call<void>("disconnect_peer", { id }),
  forgetPeer: (id: string) => call<void>("forget_peer", { id }),
  respondPrompt: (id: string, accept: boolean) => call<boolean>("respond_prompt", { id, accept }),

  describePaths: (paths: string[]) => call<PathInfo[]>("describe_paths", { paths }),
  sendFiles: (peerId: string, paths: string[]) => call<string>("send_files", { peerId, paths }),
  cancelTransfer: (id: string) => call<boolean>("cancel_transfer", { id }),
  activeTransfers: () => call<TransferView[]>("active_transfers"),
  transferHistory: (limit = 200) => call<TransferView[]>("transfer_history", { limit }),
  clearHistory: () => call<void>("clear_history"),

  setClipboardDevice: (peerId: string, enabled: boolean) => call<void>("set_clipboard_device", { peerId, enabled }),
  pushClipboardNow: (peerId: string) => call<void>("push_clipboard_now", { peerId }),
  clipboardLog: (limit = 30) => call<ClipboardLogEntry[]>("clipboard_log", { limit }),

  addShare: (path: string) => call<ShareRecord>("add_share", { path }),
  listShares: () => call<ShareRecord[]>("list_shares"),
  removeShare: (id: string) => call<void>("remove_share", { id }),
  setSharePeers: (id: string, peers: string[]) => call<void>("set_share_peers", { id, peers }),
  listRemoteShares: (peerId: string) => call<ShareInfo[]>("list_remote_shares", { peerId }),
  browseRemote: (peerId: string, shareId: string, relPath: string) =>
    call<ShareEntry[]>("browse_remote", { peerId, shareId, relPath }),
  downloadRemote: (peerId: string, shareId: string, relPath: string) =>
    call<string>("download_remote", { peerId, shareId, relPath }),

  aiStatus: () => call<AiStatus>("ai_status"),
  aiAddDocuments: (paths: string[]) => call<AddResult>("ai_add_documents", { paths }),
  aiListDocuments: () => call<DocumentInfo[]>("ai_list_documents"),
  aiRemoveDocument: (id: string) => call<void>("ai_remove_document", { id }),
  aiAsk: (question: string, docIds: string[]) => call<Answer>("ai_ask", { question, docIds }),
  aiSummarize: (docId: string) => call<Answer>("ai_summarize", { docId }),
};
