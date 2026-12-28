import { beforeEach, afterEach, describe, expect, it, vi } from 'vitest'
import { ref, nextTick } from 'vue'
import { useUnifiedBackup } from '../../src/composables/useUnifiedBackup'
import { useBeatmapTabExport } from '../../src/composables/useBeatmapTabExport'
import en from '../../src/i18n/locales/en.json'
import viLocale from '../../src/i18n/locales/vi.json'
import ja from '../../src/i18n/locales/ja.json'

const mocks = vi.hoisted(() => ({
  scan: vi.fn(), preview: vi.fn(), ids: vi.fn(), estimate: vi.fn()
}))
vi.mock('vue-i18n', () => ({
  useI18n: () => ({ t: (key: string, args?: unknown) => args ? key + JSON.stringify(args) : key })
}))
vi.mock('@/bindings/tauri', () => ({ commands: { getFilteredBeatmapsetIds: mocks.ids } }))
vi.mock('@/bridge/mappers', () => ({
  buildBeatmapFilterQuery: (q: unknown) => q,
  unwrap: async (value: unknown) => await value
}))

beforeEach(() => {
  vi.clearAllMocks()
  mocks.scan.mockResolvedValue(Array.from({length: 10}, () => ({hasReplayFile: true})))
  mocks.preview.mockResolvedValue({scoreCount: 10, replayCount: 10, pinnedSetCount: 2,
    pinnedBeatmapCount: 4, pinnedEstimatedBytes: 10485760})
  mocks.ids.mockResolvedValue([200])
  mocks.estimate.mockResolvedValue({estimatedBytes: 0, localBytes: 0, onlineBytes: 0})
  vi.stubGlobal('window', { electronAPI: {
    settings: {get: async () => ({osuStablePath: '/stable', osuLazerPath: '/lazer'})},
    multiBackup: {scanScores: mocks.scan, previewScoreScope: mocks.preview},
    backup: {estimate: mocks.estimate}
  }})
})
afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals() })

function unified() {
  return useUnifiedBackup({
    stableBackup: ref(true), lazerBackup: ref(false), backupOnlineIds: ref(true),
    backupLocalBeatmaps: ref(false), mergeCollectionNames: ref(false),
    collections: ref([]), selectedCollectionKeys: ref([]), isEstimating: ref(false),
    estimatePayload: ref(null)
  })
}

describe('Spec 005', () => {
  it('tc18_unified_backup_uses_preview_pinned_count_adds_pinned_bytes_and_surfaces_scan_errors', async () => {
    const u = unified()
    await u.updateScoresAndReplays()
    expect(u.pinnedCustomCount.value).toBe(2)
    expect(u.totalScoresCount.value).toBe(10)
    expect(u.totalEstimatedSizeText.value).toContain('10.0 MB')
    mocks.preview.mockRejectedValueOnce(new Error('preview unavailable'))
    await expect(u.updateScoresAndReplays()).resolves.toBeUndefined()
    expect(u.pinnedCustomCount.value).toBe(0)
    mocks.scan.mockRejectedValueOnce(new Error('scan failed'))
    await u.updateScoresAndReplays()
    expect(u.unifiedErrorMessage.value).toContain('backup.scores.scanError')
  })

  it('tc19_beatmaps_tab_computes_isolated_filtered_pinned_count_independent_from_unified_tab', async () => {
    const u = unified()
    await u.updateScoresAndReplays()
    const tab = useBeatmapTabExport({
      stableBackup: ref(true), lazerBackup: ref(false), backupOnlineIds: ref(false),
      backupLocalBeatmaps: ref(false), backupSelectedMapReplays: ref(true),
      includeOrphanedAndExportedReplays: ref(false), beatmapCount: ref(1),
      buildFilterPayload: () => ({})
    })
    const pinned = () => (tab as unknown as {filteredPinnedCount: {value: number}}).filteredPinnedCount.value
    mocks.preview.mockResolvedValueOnce({pinnedSetCount: 0, pinnedEstimatedBytes: 0})
    await tab.refreshFilteredEstimate()
    expect(pinned()).toBe(0)
    expect(u.pinnedCustomCount.value).toBe(2)
    expect(mocks.ids).toHaveBeenCalledTimes(1)
    expect(mocks.preview).toHaveBeenLastCalledWith(expect.objectContaining({selectedSetIds: [200]}))
    mocks.preview.mockResolvedValueOnce({pinnedSetCount: 1, pinnedEstimatedBytes: 1024})
    await tab.refreshFilteredEstimate()
    expect(pinned()).toBe(1)
    mocks.preview.mockRejectedValueOnce(new Error('unavailable'))
    await expect(tab.refreshFilteredEstimate()).resolves.toBeUndefined()
    await nextTick()
    expect(pinned()).toBe(0)
  })

  it('tc20_i18n_triangle_parity_and_placeholders_remain_100_percent_synced', () => {
    function flatten(obj: Record<string, unknown>, prefix = ''): Record<string, string> {
      const result: Record<string, string> = {}
      for (const [key, value] of Object.entries(obj)) {
        const path = prefix ? prefix + '.' + key : key
        if (typeof value === 'object' && value !== null) Object.assign(result, flatten(value as Record<string, unknown>, path))
        else result[path] = String(value)
      }
      return result
    }
    const locales = [en, viLocale, ja].map(x => flatten(x))
    const keys = Object.keys(locales[0]!).sort()
    for (const locale of locales) {
      expect(Object.keys(locale).sort()).toEqual(keys)
      expect(locale['backup.scores.scanError']).toContain('{error}')
      for (const key of keys) {
        expect(locale[key]?.trim()).toBeTruthy()
        const placeholders = (s: string) => [...new Set(s.match(/\{[a-zA-Z0-9_]+\}/g) ?? [])].sort()
        expect(placeholders(locale[key] ?? '')).toEqual(placeholders(locales[0]![key] ?? ''))
      }
    }
  })
})
