import { ref, computed, watch, type Ref, type ComputedRef } from 'vue'
import type { CollectionItem } from '@/composables/useBackupWorkflow'
import {
  loadPreviewSnapshotFromStorage,
  savePreviewSnapshotToStorage,
  type CollectionSyncStatusState
} from './useBackupPersistence'

const PREVIEW_CACHE_TTL_MS = 3_000
const PREVIEW_DEBOUNCE_MS = 200

type PreviewCacheEntry = {
  at: number
  collections: CollectionItem[]
  syncStatus: CollectionSyncStatusState
}

export interface UseCollectionPreviewDeps {
  stableBackup: Ref<boolean>
  lazerBackup: Ref<boolean>
  isSourceSelected: ComputedRef<boolean>
  mergeMode: ComputedRef<'merge' | 'split'>
  t: (key: string) => string
  onPreviewApplied: () => void
}

export function useCollectionPreview(deps: UseCollectionPreviewDeps) {
  const isSyncing = ref(false)
  const isLoadingCollections = ref(false)
  const syncCooldownUntil = ref(0)
  const nowMs = ref(Date.now())
  let cooldownTicker: ReturnType<typeof setInterval> | null = null

  const collections = ref<CollectionItem[]>([])
  const selectedCollectionKeys = ref<string[]>([])
  let hasUserExplicitlyCleared = false
  watch(selectedCollectionKeys, (next, previous) => {
    if (next.length > 0) hasUserExplicitlyCleared = false
    else if (previous.length > 0 && collections.value.length > 0) hasUserExplicitlyCleared = true
  }, { flush: 'sync' })
  const collectionReadErrors = ref<{ stable?: string; lazer?: string }>({})
  const sortKey = ref<'name' | 'maps' | 'source'>('name')
  const sortDir = ref<'asc' | 'desc'>('asc')
  const syncStatus = ref<CollectionSyncStatusState>({
    pending: 0,
    resolved: 0,
    notFound: 0,
    failed: 0,
    missingLocal: 0
  })

  const previewCache = new Map<string, PreviewCacheEntry>()
  let previewDebounceTimer: ReturnType<typeof setTimeout> | null = null
  let previewRequestSeq = 0
  let latestPreviewAppliedSeq = 0

  const allCollectionsSelected = computed(
    () =>
      collections.value.length > 0 &&
      selectedCollectionKeys.value.length === collections.value.length
  )
  const isCollectionSelectionIndeterminate = computed(
    () =>
      selectedCollectionKeys.value.length > 0 &&
      selectedCollectionKeys.value.length < collections.value.length
  )
  const sortedCollections = computed(() => {
    const items = [...collections.value]
    const direction = sortDir.value === 'asc' ? 1 : -1
    items.sort((a, b) => {
      if (sortKey.value === 'maps') {
        return (a.mapCount - b.mapCount) * direction
      }
      if (sortKey.value === 'source') {
        return a.source.localeCompare(b.source) * direction
      }
      return a.name.localeCompare(b.name) * direction
    })
    return items
  })
  const syncCooldownRemainingSeconds = computed(() => {
    const remainMs = syncCooldownUntil.value - nowMs.value
    return remainMs > 0 ? Math.ceil(remainMs / 1000) : 0
  })
  const isSyncCoolingDown = computed(() => syncCooldownRemainingSeconds.value > 0)
  const canTriggerSync = computed(() => !isSyncing.value && !isSyncCoolingDown.value)

  const buildPreviewCacheKey = (): string =>
    `${deps.stableBackup.value ? '1' : '0'}:${deps.lazerBackup.value ? '1' : '0'}:${deps.mergeMode.value}`

  const applyPreviewResult = (
    nextCollections: CollectionItem[],
    nextSyncStatus: CollectionSyncStatusState
  ): void => {
    const prevSelectedKeys = new Set(selectedCollectionKeys.value)
    const wasAllSelected =
      collections.value.length > 0 &&
      collections.value.every((c) => prevSelectedKeys.has(c.key))

    collections.value = nextCollections
    syncStatus.value = nextSyncStatus

    if (hasUserExplicitlyCleared && prevSelectedKeys.size === 0) {
      selectedCollectionKeys.value = []
      return
    }
    if (wasAllSelected || prevSelectedKeys.size === 0) {
      selectedCollectionKeys.value = nextCollections.map((item) => item.key)
      return
    }

    const selectedNames = new Set<string>()
    for (const key of prevSelectedKeys) {
      const colonIdx = key.indexOf(':')
      selectedNames.add(colonIdx !== -1 ? key.slice(colonIdx + 1) : key)
    }

    const nextSelected = nextCollections
      .filter((item) => prevSelectedKeys.has(item.key) || selectedNames.has(item.name))
      .map((item) => item.key)

    selectedCollectionKeys.value =
      nextSelected.length > 0 ? nextSelected : nextCollections.map((item) => item.key)
  }

  const loadPreviewSnapshot = (): void => {
    if (!deps.isSourceSelected.value) return
    const currentKey = buildPreviewCacheKey()
    const snapshot = loadPreviewSnapshotFromStorage(currentKey)
    if (!snapshot) return
    applyPreviewResult(snapshot.collections, snapshot.syncStatus)
    previewCache.set(currentKey, {
      at: snapshot.at,
      collections: snapshot.collections,
      syncStatus: snapshot.syncStatus
    })
  }

  const loadCollectionPreview = async (options?: {
    forceRefresh?: boolean
    minLoadingMs?: number
  }): Promise<void> => {
    if (!deps.isSourceSelected.value) {
      collections.value = []
      selectedCollectionKeys.value = []
      collectionReadErrors.value = {}
      previewCache.clear()
      return
    }

    const cacheKey = buildPreviewCacheKey()
    if (!options?.forceRefresh) {
      const cached = previewCache.get(cacheKey)
      if (cached && Date.now() - cached.at < PREVIEW_CACHE_TTL_MS) {
        applyPreviewResult(cached.collections, cached.syncStatus)
        return
      }
    }

    const requestSeq = ++previewRequestSeq
    isLoadingCollections.value = true
    const startTime = performance.now()
    const minLoadingMs = options?.minLoadingMs ?? 400

    try {
      const response = await window.electronAPI.backup.previewCollections({
        stable: deps.stableBackup.value,
        lazer: deps.lazerBackup.value,
        mergeMode: deps.mergeMode.value
      })

      if (!response.success) {
        throw new Error(response.error || deps.t('backup.error'))
      }

      if (requestSeq < latestPreviewAppliedSeq) {
        return
      }

      if (minLoadingMs > 0) {
        const elapsed = performance.now() - startTime
        if (elapsed < minLoadingMs) {
          await new Promise((resolve) => setTimeout(resolve, minLoadingMs - elapsed))
        }
        if (requestSeq < latestPreviewAppliedSeq) {
          return
        }
      }

      latestPreviewAppliedSeq = requestSeq
      collectionReadErrors.value = response.errors ?? {}
      applyPreviewResult(response.collections, response.syncStatus)
      previewCache.set(cacheKey, {
        at: Date.now(),
        collections: response.collections,
        syncStatus: response.syncStatus
      })
      savePreviewSnapshotToStorage(cacheKey, response.collections, response.syncStatus)
      deps.onPreviewApplied()
    } finally {
      if (requestSeq >= latestPreviewAppliedSeq) {
        isLoadingCollections.value = false
      }
    }
  }

  const scheduleCollectionPreviewLoad = (options?: {
    forceRefresh?: boolean
    immediate?: boolean
    minLoadingMs?: number
  }): void => {
    if (previewDebounceTimer) {
      clearTimeout(previewDebounceTimer)
      previewDebounceTimer = null
    }
    const run = (): void => {
      void loadCollectionPreview({
        forceRefresh: options?.forceRefresh,
        minLoadingMs: options?.minLoadingMs
      })
    }
    if (options?.immediate) {
      run()
      return
    }
    previewDebounceTimer = setTimeout(run, PREVIEW_DEBOUNCE_MS)
  }

  const updateCooldownTicker = (): void => {
    if (syncCooldownUntil.value > Date.now()) {
      if (!cooldownTicker) {
        cooldownTicker = setInterval(() => {
          nowMs.value = Date.now()
          if (nowMs.value >= syncCooldownUntil.value && cooldownTicker) {
            clearInterval(cooldownTicker)
            cooldownTicker = null
          }
        }, 500)
      }
    } else if (cooldownTicker) {
      clearInterval(cooldownTicker)
      cooldownTicker = null
    }
  }

  const syncMissingNow = async (retryNotFound = false): Promise<void> => {
    if (!canTriggerSync.value) return
    try {
      isSyncing.value = true
      const sources: Array<'stable' | 'lazer'> = []
      if (deps.stableBackup.value) sources.push('stable')
      if (deps.lazerBackup.value) sources.push('lazer')
      const syncResponse = await window.electronAPI.database.syncCollections(
        retryNotFound ? { retryNotFound: true, sources, selectedCollectionKeys: [...selectedCollectionKeys.value] } : undefined
      )
      if (!syncResponse.success) {
        throw new Error(syncResponse.error || deps.t('backup.error'))
      }
      nowMs.value = Date.now()
      if (syncResponse.reason === 'cooldown' && typeof syncResponse.retryAfterMs === 'number') {
        syncCooldownUntil.value = Date.now() + syncResponse.retryAfterMs
      } else {
        syncCooldownUntil.value = Date.now() + 5_000
      }
      updateCooldownTicker()
      if (syncResponse.status) {
        syncStatus.value = syncResponse.status
      }
      await loadCollectionPreview({ forceRefresh: true, minLoadingMs: 400 })
    } catch (error) {
      console.error(error)
    } finally {
      isSyncing.value = false
    }
  }

  const retryNotFoundNow = async (): Promise<void> => {
    await syncMissingNow(true)
  }

  const toggleSelectAllCollections = (value: boolean | null): void => {
    hasUserExplicitlyCleared = !value
    selectedCollectionKeys.value = value ? collections.value.map((item) => item.key) : []
  }

  const setSort = (key: 'name' | 'maps' | 'source'): void => {
    if (sortKey.value === key) {
      sortDir.value = sortDir.value === 'asc' ? 'desc' : 'asc'
      return
    }
    sortKey.value = key
    sortDir.value = 'asc'
  }

  const getSortIndicator = (key: 'name' | 'maps' | 'source'): string => {
    if (sortKey.value !== key) return ''
    return sortDir.value === 'asc' ? '▲' : '▼'
  }

  const getSourceLabel = (source: CollectionItem['source']): string => {
    if (source === 'stable') return deps.t('backup.collection.sources.stable')
    if (source === 'lazer') return deps.t('backup.collection.sources.lazer')
    return deps.t('backup.collection.sources.both')
  }

  const teardownPreview = (): void => {
    if (previewDebounceTimer) {
      clearTimeout(previewDebounceTimer)
      previewDebounceTimer = null
    }
    if (cooldownTicker) {
      clearInterval(cooldownTicker)
      cooldownTicker = null
    }
  }

  return {
    isSyncing,
    isLoadingCollections,
    collections,
    selectedCollectionKeys,
    collectionReadErrors,
    sortKey,
    syncStatus,
    allCollectionsSelected,
    isCollectionSelectionIndeterminate,
    sortedCollections,
    syncCooldownRemainingSeconds,
    isSyncCoolingDown,
    canTriggerSync,
    loadPreviewSnapshot,
    scheduleCollectionPreviewLoad,
    updateCooldownTicker,
    syncMissingNow,
    retryNotFoundNow,
    toggleSelectAllCollections,
    setSort,
    getSortIndicator,
    getSourceLabel,
    teardownPreview
  }
}
