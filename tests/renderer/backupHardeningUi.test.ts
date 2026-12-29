import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import type { SkinRecord, UnifiedBackupRequest_Deserialize } from '@/bindings/tauri'
import type { ExportEstimateResult } from '@/preload/electronApiTypes'
import type { CollectionItem } from '@/composables/useBackupWorkflow'
import { useUnifiedBackup } from '@/composables/useUnifiedBackup'
import { useBeatmapTabExport } from '@/composables/useBeatmapTabExport'

const mocks = vi.hoisted(() => ({
  scanScores: vi.fn(),
  previewScoreScope: vi.fn(),
  scanSkins: vi.fn(),
  selectDirectory: vi.fn(),
  runUnified: vi.fn(),
  getFilteredBeatmapsetIds: vi.fn(),
  estimateBackup: vi.fn()
}))

vi.mock('vue-i18n', () => ({
  useI18n: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params ? `${key}:${JSON.stringify(params)}` : key
  })
}))

vi.mock('@/bindings/tauri', () => ({
  commands: {
    getFilteredBeatmapsetIds: mocks.getFilteredBeatmapsetIds
  }
}))

vi.mock('@/bridge/mappers', () => ({
  buildBeatmapFilterQuery: (q: unknown) => q,
  unwrap: async (value: unknown) => await value
}))

function createSkin(id: string, totalBytes = 1024): SkinRecord {
  return {
    id,
    name: id,
    creator: 'Creator',
    source: 'stable',
    classification: 'universal',
    fileCount: 5,
    totalBytes,
    folderOrHashPath: `D:/osu/Skins/${id}`,
    isProtected: false,
    deletePending: false,
    normalizedName: id.toLowerCase(),
    contentFingerprint: `fp_${id}`
  }
}

function createCollection(key: string): CollectionItem {
  return {
    key,
    name: key,
    source: 'stable',
    mapCount: 3,
    resolvedCount: 3,
    pendingCount: 0,
    apiNotFoundCount: 0,
    missingLocalCount: 0
  }
}

describe('Backup Hardening UI (F-08 & F-09)', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.scanScores.mockResolvedValue([{ hasReplayFile: true }])
    mocks.previewScoreScope.mockResolvedValue({
      scoreCount: 5,
      replayCount: 5,
      pinnedBeatmapCount: 4,
      pinnedSetCount: 2,
      pinnedEstimatedBytes: 10 * 1024 * 1024, // 10.0 MB total pinned
      pinnedExtraBytes: 3 * 1024 * 1024 // 3.0 MB extra (LocallyEdited / OutdatedOnline)
    })
    mocks.scanSkins.mockResolvedValue([createSkin('stable:skin1', 2 * 1024 * 1024)])
    mocks.selectDirectory.mockResolvedValue('D:/Backups')
    mocks.runUnified.mockResolvedValue({
      summary: {
        totalBeatmapsets: 1,
        totalBeatmaps: 1,
        totalCollections: 0,
        totalSkins: 0,
        totalScores: 5,
        totalReplays: 5,
        totalArchiveBytes: 0,
        outputPath: 'D:/Backups/out'
      },
      warnings: [],
      autoSyncedSources: []
    })
    mocks.getFilteredBeatmapsetIds.mockResolvedValue([101, 102])
    mocks.estimateBackup.mockResolvedValue({
      count: 2,
      localCount: 1,
      estimatedBytes: 20 * 1024 * 1024,
      onlineBytes: 0,
      localBytes: 20 * 1024 * 1024
    })

    vi.stubGlobal('window', {
      electronAPI: {
        settings: {
          get: async () => ({ osuStablePath: 'D:/osu', osuLazerPath: 'D:/lazer' })
        },
        multiBackup: {
          scanScores: mocks.scanScores,
          previewScoreScope: mocks.previewScoreScope,
          scanSkins: mocks.scanSkins,
          runUnified: mocks.runUnified
        },
        backup: {
          estimate: mocks.estimateBackup
        },
        system: {
          selectDirectory: mocks.selectDirectory
        }
      }
    })
  })

  afterEach(() => {
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  })

  it('F-08a: useUnifiedBackup adds pinnedExtraBytes without double-counting localBytes when beatmaps + localBeatmaps + scores are enabled', async () => {
    const estimatePayload = ref<ExportEstimateResult | null>({
      count: 10,
      localCount: 2,
      estimatedBytes: 20 * 1024 * 1024,
      onlineBytes: 0,
      localBytes: 20 * 1024 * 1024
    })

    const u = useUnifiedBackup({
      stableBackup: ref(true),
      lazerBackup: ref(false),
      backupOnlineIds: ref(true),
      backupLocalBeatmaps: ref(true),
      mergeCollectionNames: ref(false),
      collections: ref([]),
      selectedCollectionKeys: ref([]),
      isEstimating: ref(false),
      estimatePayload
    })

    u.includeBeatmaps.value = true
    u.includeSkins.value = false
    u.includeCollections.value = false
    u.includeScores.value = true

    await u.updateScoresAndReplays()

    expect(u.pinnedEstimatedBytes.value).toBe(10 * 1024 * 1024)
    expect(u.pinnedExtraBytes.value).toBe(3 * 1024 * 1024)
    // 20 MB localBytes + 3 MB pinnedExtraBytes = 23.0 MB (NOT 20 + 10 = 30 MB, and NOT 20 + 0 = 20 MB)
    expect(u.totalEstimatedSizeText.value).toBe('~23.0 MB')
  })

  it('F-08b: useUnifiedBackup adds full pinnedEstimatedBytes and passes backupLocalBeatmaps=false when includeBeatmaps is false even if hidden backupLocalBeatmaps is true', async () => {
    const estimatePayload = ref<ExportEstimateResult | null>({
      count: 10,
      localCount: 2,
      estimatedBytes: 20 * 1024 * 1024,
      onlineBytes: 0,
      localBytes: 20 * 1024 * 1024
    })

    const u = useUnifiedBackup({
      stableBackup: ref(true),
      lazerBackup: ref(false),
      backupOnlineIds: ref(true),
      backupLocalBeatmaps: ref(true), // hidden stale toggle when includeBeatmaps is unchecked
      mergeCollectionNames: ref(false),
      collections: ref([]),
      selectedCollectionKeys: ref([]),
      isEstimating: ref(false),
      estimatePayload
    })

    u.includeBeatmaps.value = false
    u.includeSkins.value = false
    u.includeCollections.value = false
    u.includeScores.value = true

    await u.updateScoresAndReplays()

    expect(u.totalEstimatedSizeText.value).toBe('~10.0 MB')

    await u.handleUnifiedExport()
    expect(mocks.runUnified).toHaveBeenCalledTimes(1)
    const sentReq = mocks.runUnified.mock.calls[0]?.[0] as UnifiedBackupRequest_Deserialize
    expect(sentReq.includeBeatmaps).toBe(false)
    expect(sentReq.backupLocalBeatmaps).toBe(false)
    expect(sentReq.backupSelectedMapReplays).toBe(true)
  })

  it('F-08c: useBeatmapTabExport adds filteredPinnedExtraBytes in offlineOnly mode, 0 in allFiltered mode, and filteredPinnedBytes when backupLocalBeatmaps is false', async () => {
    const backupLocalBeatmaps = ref(true)
    const tab = useBeatmapTabExport({
      stableBackup: ref(true),
      lazerBackup: ref(false),
      backupOnlineIds: ref(true),
      backupLocalBeatmaps,
      backupSelectedMapReplays: ref(true),
      includeOrphanedAndExportedReplays: ref(false),
      beatmapCount: ref(2),
      buildFilterPayload: () => ({})
    })

    // 1. offlineOnly + backupLocalBeatmaps=true => 20 MB + 3 MB pinnedExtraBytes = 23 MB
    tab.oszPackagingScope.value = 'offlineOnly'
    await tab.refreshFilteredEstimate()
    expect(tab.filteredPinnedExtraBytes.value).toBe(3 * 1024 * 1024)
    expect(tab.filteredEstimateBytes.value).toBe(23 * 1024 * 1024)

    // 2. allFiltered + backupLocalBeatmaps=true => 20 MB + 0 extra = 20 MB
    tab.oszPackagingScope.value = 'allFiltered'
    await tab.refreshFilteredEstimate()
    expect(tab.filteredEstimateBytes.value).toBe(20 * 1024 * 1024)

    // 3. backupLocalBeatmaps=false => 20 MB + 10 MB full pinnedEstimatedBytes = 30 MB
    backupLocalBeatmaps.value = false
    await tab.refreshFilteredEstimate()
    expect(tab.filteredEstimateBytes.value).toBe(30 * 1024 * 1024)
  })

  it('F-09: canRunUnifiedExport rejects empty category sub-selections in both Full and Lite modes', async () => {
    const stableBackup = ref(true)
    const lazerBackup = ref(false)
    const backupOnlineIds = ref(false)
    const backupLocalBeatmaps = ref(false)
    const collections = ref<CollectionItem[]>([createCollection('stable:Fav')])
    const selectedCollectionKeys = ref<string[]>([])

    const u = useUnifiedBackup({
      stableBackup,
      lazerBackup,
      backupOnlineIds,
      backupLocalBeatmaps,
      mergeCollectionNames: ref(false),
      collections,
      selectedCollectionKeys,
      isEstimating: ref(false),
      estimatePayload: ref(null)
    })

    // Turn off unrelated categories first
    u.includeSkins.value = false
    u.includeScores.value = false
    u.includeCollections.value = false

    // 1. Full mode: includeBeatmaps=true with backupOnlineIds=false && backupLocalBeatmaps=false => false
    u.outputFormat.value = 'bundle'
    u.includeBeatmaps.value = true
    expect(u.canRunUnifiedExport.value).toBe(false)

    // Enabling backupLocalBeatmaps makes Full mode valid
    backupLocalBeatmaps.value = true
    expect(u.canRunUnifiedExport.value).toBe(true)

    // 2. Lite mode: backupOnlineIds=false even with backupLocalBeatmaps=true => false
    u.outputFormat.value = 'manifest'
    expect(u.canRunUnifiedExport.value).toBe(false)

    // Enabling backupOnlineIds makes Lite mode valid
    backupOnlineIds.value = true
    expect(u.canRunUnifiedExport.value).toBe(true)

    // 3. Full mode: includeSkins=true with 0/N skins selected => false; 1/N => true
    u.outputFormat.value = 'bundle'
    u.includeBeatmaps.value = false
    u.includeSkins.value = true
    expect(u.effectiveSkinCount.value).toBe(0)
    expect(u.canRunUnifiedExport.value).toBe(false)

    await u.loadSkinsMetadata()
    expect(u.effectiveSkinCount.value).toBe(1)
    expect(u.canRunUnifiedExport.value).toBe(true)

    // 4. Full & Lite mode: includeCollections=true with 0/N collections => false; 1/N => true
    u.includeSkins.value = false
    u.includeCollections.value = true
    expect(u.effectiveCollectionCount.value).toBe(0)
    expect(u.canRunUnifiedExport.value).toBe(false)

    u.outputFormat.value = 'manifest'
    expect(u.canRunUnifiedExport.value).toBe(false)

    selectedCollectionKeys.value = ['stable:Fav']
    expect(u.canRunUnifiedExport.value).toBe(true)

    u.outputFormat.value = 'bundle'
    expect(u.canRunUnifiedExport.value).toBe(true)

    // 5. Full mode: includeScores=true remains valid when source selected
    u.includeCollections.value = false
    u.includeScores.value = true
    expect(u.canRunUnifiedExport.value).toBe(true)

    // 6. No source selected => always false
    stableBackup.value = false
    expect(u.canRunUnifiedExport.value).toBe(false)
  })
})
