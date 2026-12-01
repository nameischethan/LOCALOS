// Mirrors the camelCase JSON produced by crates/localos-core/src/model.rs.

export type PeerStatus = "connected" | "available" | "offline";

export interface PeerView {
  id: string;
  name: string;
  kind: string;
  status: PeerStatus;
  trusted: boolean;
  addresses: string[];
  port: number;
  source: "mdns" | "manual" | "known";
  clipboardSync: boolean;
  lastSeen: number;
  fingerprintShort: string;
}

export type TransferStatus = "waiting" | "active" | "completed" | "failed" | "cancelled" | "rejected";
export type TransferDirection = "send" | "receive" | "download" | "upload";

export interface TransferView {
  id: string;
  direction: TransferDirection;
  peerId: string;
  peerName: string;
  name: string;
  fileCount: number;
  totalBytes: number;
  transferredBytes: number;
  speedBps: number;
  etaSecs: number | null;
  status: TransferStatus;
  error: string | null;
  currentFile: string | null;
  startedAt: number;
  finishedAt: number | null;
}

export interface Settings {
  deviceName: string;
  downloadDir: string;
  discoverable: boolean;
  discoverOnLaunch: boolean;
  hideDeviceKind: boolean;
  theme: "dark" | "light";
  clipboardEnabled: boolean;
  clipboardSend: boolean;
  clipboardReceive: boolean;
  clipboardLogPreviews: boolean;
  ollamaUrl: string;
  ollamaModel: string;
}

export type NetworkState = "no_lan" | "lan_no_devices" | "lan_with_devices";

export interface NetworkStatus {
  hasLan: boolean;
  hasInternet: boolean;
  interfaces: string[];
  peersOnline: number;
  state: NetworkState;
}

export interface AppInfo {
  deviceName: string;
  deviceId: string;
  fingerprintShort: string;
  port: number;
  addresses: string[];
  platform: string;
  version: string;
  discoveryActive: boolean;
}

export interface ShareRecord {
  id: string;
  path: string;
  name: string;
  isDir: boolean;
  allowedPeers: string[];
  createdAt: number;
}
export interface ShareInfo {
  id: string;
  name: string;
  isDir: boolean;
}
export interface ShareEntry {
  name: string;
  isDir: boolean;
  size: number;
}

export interface ClipboardLogEntry {
  id: number;
  direction: "sent" | "received";
  peerName: string;
  preview: string;
  length: number;
  at: number;
}

export interface PathInfo {
  path: string;
  name: string;
  isDir: boolean;
  size: number;
  fileCount: number;
}

export interface DocumentInfo {
  id: string;
  name: string;
  path: string;
  kind: "pdf" | "text";
  charCount: number;
  chunkCount: number;
}
export interface AddResult {
  added: DocumentInfo[];
  errors: string[];
}
export interface AnswerSource {
  docName: string;
  chunkIndex: number;
  snippet: string;
}
export interface Answer {
  kind: "document" | "excerpts" | "unsupported";
  answer: string;
  sources: AnswerSource[];
  model: string | null;
}
export interface AiStatus {
  state: "ready" | "no_model" | "unavailable";
  url: string;
  models: string[];
  selected: string | null;
  message: string;
}

// ---- event payloads
export interface PairRequest {
  requestId: string;
  peerId: string;
  name: string;
  kind: string;
  code: string;
}
export interface PairWaiting {
  peerId: string;
  name: string;
  code: string;
}
export interface TransferRequest {
  transferId: string;
  peerId: string;
  peerName: string;
  name: string;
  fileCount: number;
  totalBytes: number;
  preview: string[];
  destination: string;
}

export interface Toast {
  id: number;
  kind: "info" | "success" | "error";
  text: string;
}

export type PageId =
  | "home"
  | "devices"
  | "transfer"
  | "clipboard"
  | "drop"
  | "ai"
  | "shares"
  | "history"
  | "settings";
