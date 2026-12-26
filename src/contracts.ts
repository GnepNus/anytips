export type ItemType = "note" | "host" | "url";

export interface VaultStatus {
  initialized: boolean;
  unlocked: boolean;
  vaultId: string | null;
  deviceId: string;
  deviceName: string;
  epoch: number;
  itemCount: number;
}

export interface FieldView {
  id: string;
  label: string;
  value: string | null;
  secret: boolean;
  hasValue: boolean;
}

export interface ItemSummary {
  id: string;
  itemType: ItemType;
  title: string;
  preview: string;
  tags: string[];
  pinned: boolean;
  conflictCount: number;
  secretCount: number;
  createdAt: number;
  updatedAt: number;
}

export interface ItemDetail {
  id: string;
  itemType: ItemType;
  title: string;
  body: string;
  tags: string[];
  pinned: boolean;
  fields: FieldView[];
  conflictCount: number;
  version: number;
  createdAt: number;
  updatedAt: number;
}

export interface FieldInput {
  id?: string;
  label: string;
  value?: string;
  secret: boolean;
}

export interface ItemInput {
  itemType: ItemType;
  title: string;
  body: string;
  tags: string[];
  pinned: boolean;
  fields: FieldInput[];
}

export interface SearchHit {
  item: ItemSummary;
  score: number;
  matchedFields: string[];
  secretMatched: boolean;
}

export interface ConflictValue {
  value: string;
  deviceId: string;
  updatedAt: number;
}

export interface ConflictInfo {
  itemId: string;
  fieldId: string;
  fieldLabel: string;
  secret: boolean;
  values: ConflictValue[];
}

export type PeerState = "offline" | "discovered" | "pairing" | "syncing" | "online" | "revoked";

export interface PeerView {
  deviceId: string;
  deviceName: string;
  address: string | null;
  state: PeerState;
  paired: boolean;
  lastSyncAt: number | null;
  error: string | null;
}

export interface SyncStatus {
  running: boolean;
  discovering: boolean;
  listenAddress: string | null;
  vaultEpoch: number;
  peers: PeerView[];
  lastError: string | null;
}

export interface PairingOffer {
  sessionId: string;
  code: string;
  address: string;
  expiresAt: number;
  role: "host" | "join";
}

export interface CopyResult {
  copied: boolean;
  clearsAt: number | null;
}

export interface SyncReport {
  peerId: string;
  sentChanges: number;
  receivedChanges: number;
  finishedAt: number;
}

export interface ShortcutStatus {
  quickSearch: string;
  quickCapture: string;
  quickSearchActive: boolean;
  quickCaptureActive: boolean;
}

