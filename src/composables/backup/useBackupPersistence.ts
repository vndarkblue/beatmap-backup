import type { Ref } from 'vue'
import { STORAGE_KEYS } from '@/config/frontendConstants'
import type { CollectionItem } from '@/composables/useBackupWorkflow'

const STORAGE_KEY = STORAGE_KEYS.BACKUP_TOGGLE_STATE
const PREVIEW_SNAPSHOT_STORAGE_KEY = STORAGE_KEYS.BACKUP_COLLECTION_PREVIEW_SNAPSHOT

export type CollectionSyncStatusState = {
  pending: number
  resolved: number
  notFound: number
  failed: number
  missingLocal: number
}

export type BackupToggleState = {
  stableBackup: boolean
  lazerBackup: boolean
  backupOnlineIds: boolean
  backupLocalBeatmaps: boolean
  backupByCollection: boolean
  mergeCollectionNames: boolean
  collectionBackupOnlineIds?: boolean
  collectionBackupLocalBeatmaps?: boolean
}

export type PreviewSnapshot = {
  cacheKey: string
  at: number
  collections: CollectionItem[]
  syncStatus: CollectionSyncStatusState
}

export interface BackupToggleRefs {
  stableBackup: Ref<boolean>
  lazerBackup: Ref<boolean>
  backupOnlineIds: Ref<boolean>
  backupLocalBeatmaps: Ref<boolean>
  backupByCollection: Ref<boolean>
  mergeCollectionNames: Ref<boolean>
  collectionBackupOnlineIds: Ref<boolean>
  collectionBackupLocalBeatmaps: Ref<boolean>
}

export function saveBackupToggleState(refs: BackupToggleRefs): void {
  const state: BackupToggleState = {
    stableBackup: refs.stableBackup.value,
    lazerBackup: refs.lazerBackup.value,
    backupOnlineIds: refs.backupOnlineIds.value,
    backupLocalBeatmaps: refs.backupLocalBeatmaps.value,
    backupByCollection: refs.backupByCollection.value,
    mergeCollectionNames: refs.mergeCollectionNames.value,
    collectionBackupOnlineIds: refs.collectionBackupOnlineIds.value,
    collectionBackupLocalBeatmaps: refs.collectionBackupLocalBeatmaps.value
  }
  localStorage.setItem(STORAGE_KEY, JSON.stringify(state))
}

export function loadBackupToggleState(refs: BackupToggleRefs): void {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (!raw) return
    const parsed = JSON.parse(raw) as Partial<BackupToggleState>
    refs.stableBackup.value = Boolean(parsed.stableBackup)
    refs.lazerBackup.value = Boolean(parsed.lazerBackup)
    refs.backupOnlineIds.value =
      typeof parsed.backupOnlineIds === 'boolean' ? parsed.backupOnlineIds : true
    refs.backupLocalBeatmaps.value = Boolean(parsed.backupLocalBeatmaps)
    refs.backupByCollection.value = Boolean(parsed.backupByCollection)
    refs.mergeCollectionNames.value =
      typeof parsed.mergeCollectionNames === 'boolean' ? parsed.mergeCollectionNames : true
    refs.collectionBackupOnlineIds.value =
      typeof parsed.collectionBackupOnlineIds === 'boolean'
        ? parsed.collectionBackupOnlineIds
        : true
    refs.collectionBackupLocalBeatmaps.value = Boolean(parsed.collectionBackupLocalBeatmaps)
  } catch {
    // Ignore invalid persisted data.
  }
}

export function savePreviewSnapshotToStorage(
  cacheKey: string,
  nextCollections: CollectionItem[],
  nextSyncStatus: CollectionSyncStatusState
): void {
  const snapshot: PreviewSnapshot = {
    cacheKey,
    at: Date.now(),
    collections: nextCollections,
    syncStatus: nextSyncStatus
  }
  localStorage.setItem(PREVIEW_SNAPSHOT_STORAGE_KEY, JSON.stringify(snapshot))
}

export function loadPreviewSnapshotFromStorage(cacheKey: string): PreviewSnapshot | null {
  try {
    const raw = localStorage.getItem(PREVIEW_SNAPSHOT_STORAGE_KEY)
    if (!raw) return null
    const snapshot = JSON.parse(raw) as PreviewSnapshot
    if (snapshot.cacheKey !== cacheKey) return null
    return snapshot
  } catch {
    return null
  }
}
