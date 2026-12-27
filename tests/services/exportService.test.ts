import { beforeEach, describe, expect, it, vi } from 'vitest'

const mockGetOsuStablePath = vi.fn<() => string | null>()
const mockGetOsuLazerPath = vi.fn<() => string | null>()
const mockExistsSync = vi.fn<(path: string) => boolean>()
const mockReaddirSync = vi.fn<(path: string) => string[]>()
const mockWriteFileSync = vi.fn()
const mockAtomicWriteFile = vi.fn<() => Promise<void>>().mockResolvedValue(undefined)
const mockGetBeatmapsetIds = vi.fn<(opts?: unknown) => Promise<number[]>>()
const mockGetLazerLocalBeatmapsets = vi.fn<(opts?: unknown) => Promise<unknown[]>>()
const mockShowSaveDialog = vi.fn()
const mockScanStableBeatmapFolders = vi.fn()
const mockExportStableLocalBeatmaps = vi.fn()
const mockExportLazerLocalBeatmaps = vi.fn()

vi.mock('../../src/utils/fileUtils', () => ({
  atomicWriteFile: (...args: unknown[]) => mockAtomicWriteFile(...args)
}))

vi.mock('../../src/services/settingsStore', () => ({
  getOsuStablePath: () => mockGetOsuStablePath(),
  getOsuLazerPath: () => mockGetOsuLazerPath()
}))

vi.mock('fs', () => ({
  default: {
    existsSync: (path: string) => mockExistsSync(path),
    readdirSync: (path: string) => mockReaddirSync(path),
    writeFileSync: (...args: unknown[]) => mockWriteFileSync(...args)
  }
}))

vi.mock('../../src/services/realmService', () => ({
  realmService: {
    getBeatmapsetIds: (opts?: unknown) => mockGetBeatmapsetIds(opts),
    getLazerLocalBeatmapsets: (opts?: unknown) => mockGetLazerLocalBeatmapsets(opts)
  }
}))

vi.mock('../../src/services/localBeatmapExport', () => ({
  localBeatmapExport: {
    scanStableBeatmapFolders: (...args: unknown[]) => mockScanStableBeatmapFolders(...args),
    exportStableLocalBeatmaps: (...args: unknown[]) => mockExportStableLocalBeatmaps(...args),
    exportLazerLocalBeatmaps: (...args: unknown[]) => mockExportLazerLocalBeatmaps(...args)
  }
}))

vi.mock('electron', () => ({
  dialog: {
    showSaveDialog: (...args: unknown[]) => mockShowSaveDialog(...args)
  }
}))

vi.mock('../../src/services/collection/collectionService', () => ({
  collectionService: {
    resolveCollectionBeatmapsetIds: vi.fn()
  }
}))

describe('exportService', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mockGetOsuStablePath.mockReturnValue('C:/osu')
    mockExistsSync.mockReturnValue(true)
    mockGetBeatmapsetIds.mockResolvedValue([])
  })

  it('tracks folder scan summary for estimate with skipped invalid names', async () => {
    mockReaddirSync.mockReturnValue(['123 good', 'invalid', '456 another', 'x 789'])
    const { exportService } = await import('../../src/services/exportService')

    const result = await exportService.estimateExportData({
      stable: true,
      lazer: false
    })

    expect(result.count).toBe(2)
    expect(exportService.getLastStableFolderScanSummary()).toEqual({
      processedFolders: 4,
      matchedIds: 2,
      skippedInvalidNames: 2
    })
  })

  it('reuses scan summary path during export and dedupes stable+lazer ids', async () => {
    mockReaddirSync.mockReturnValue(['100 a', '200 b'])
    mockGetBeatmapsetIds.mockResolvedValue([200, 300])
    mockShowSaveDialog.mockResolvedValue({ filePath: 'C:/out.bbak' })
    const { exportService } = await import('../../src/services/exportService')

    const result = await exportService.exportData({
      stable: true,
      lazer: true
    })

    expect(result.success).toBe(true)
    expect(result.count).toBe(3)
    expect(exportService.getLastStableFolderScanSummary()).toEqual({
      processedFolders: 2,
      matchedIds: 2,
      skippedInvalidNames: 0
    })

    expect(mockAtomicWriteFile).toHaveBeenCalledWith(
      'C:/out.bbak',
      expect.stringContaining('# Beatmap Backup File')
    )
    const writtenContent = mockAtomicWriteFile.mock.calls[0][1] as string
    expect(writtenContent).toContain('100')
    expect(writtenContent).toContain('200')
    expect(writtenContent).toContain('300')
  })

  it('returns success: false when save dialog is canceled by user', async () => {
    mockReaddirSync.mockReturnValue(['100 a'])
    mockShowSaveDialog.mockResolvedValue({ canceled: true, filePath: undefined })
    const { exportService } = await import('../../src/services/exportService')

    const result = await exportService.exportData({
      stable: true,
      lazer: false
    })

    expect(result.success).toBe(false)
    expect(result.count).toBe(0)
    expect(mockAtomicWriteFile).not.toHaveBeenCalled()
  })

  it('demotes outdated beatmapset IDs from .bbak and redirects them to .osz export when exportOutdatedAsOsz is enabled', async () => {
    mockGetOsuLazerPath.mockReturnValue('C:/lazer')
    mockReaddirSync.mockReturnValue(['100 clean', '200 modified', '300 clean2'])
    mockScanStableBeatmapFolders.mockReturnValue({
      count: 2,
      localCount: 1,
      outdatedCount: 1,
      outdatedBeatmapsetIds: [200],
      skipped: {
        withBeatmapsetId: 2,
        withoutOsuFile: 0,
        withoutMatchingCollectionMd5: 0
      }
    })
    mockGetBeatmapsetIds.mockResolvedValue([300])
    mockGetLazerLocalBeatmapsets.mockResolvedValue([
      {
        id: 'uuid-400',
        onlineId: 400,
        isOutdatedOrModified: true,
        title: 'Outdated Lazer',
        artist: 'Artist',
        files: [{ filename: 'a.osu', hash: 'h1' }]
      }
    ])
    mockExportStableLocalBeatmaps.mockReturnValue({
      success: true,
      count: 2,
      outdatedCount: 1,
      outputPath: 'C:/backup-out',
      skipped: {
        withBeatmapsetId: 2,
        withoutOsuFile: 0,
        withoutMatchingCollectionMd5: 0
      }
    })
    mockExportLazerLocalBeatmaps.mockReturnValue({
      success: true,
      count: 1,
      outdatedCount: 1,
      outputPath: 'C:/backup-out',
      skipped: { noExportableFiles: 0, totalMissingFiles: 0 }
    })
    mockShowSaveDialog.mockResolvedValue({ filePath: 'C:/backup-20261027.bbak' })

    const { exportService } = await import('../../src/services/exportService')

    const estimate = await exportService.estimateExportData({
      stable: true,
      lazer: true,
      backupOnlineIds: true,
      backupLocalBeatmaps: true,
      exportOutdatedAsOsz: true
    })

    // 200 was demoted from [100, 200, 300] -> remaining online IDs: [100, 300] (2 IDs)
    expect(estimate.count).toBe(2)
    expect(estimate.localCount).toBe(3)
    expect(estimate.outdatedCount).toBe(2)

    const exportRes = await exportService.exportData({
      stable: true,
      lazer: true,
      backupOnlineIds: true,
      backupLocalBeatmaps: true,
      exportOutdatedAsOsz: true
    })

    expect(exportRes.success).toBe(true)
    expect(exportRes.count).toBe(2)
    const writtenContent = mockAtomicWriteFile.mock.calls[0][1] as string
    expect(writtenContent).toContain('100')
    expect(writtenContent).not.toContain('200')
    expect(writtenContent).toContain('300')
    expect(exportRes.local?.count).toBe(2)
    expect(exportRes.local?.outdatedCount).toBe(1)
    expect(exportRes.localLazer?.count).toBe(1)
    expect(exportRes.localLazer?.outdatedCount).toBe(1)
  })
})
