import fs from 'fs'
import os from 'os'
import path from 'path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const mockGetOsuStablePath = vi.fn<() => string>()
const mockGetOsuLazerPath = vi.fn<() => string>()
const mockShowSaveDialog = vi.fn()

vi.mock('../../src/services/settingsStore', () => ({
  getOsuStablePath: () => mockGetOsuStablePath(),
  getOsuLazerPath: () => mockGetOsuLazerPath()
}))

vi.mock('electron', () => ({
  dialog: {
    showSaveDialog: (...args: unknown[]) => mockShowSaveDialog(...args),
    showOpenDialog: vi.fn()
  }
}))

vi.mock('../../src/services/realmService', () => ({
  realmService: {
    getBeatmapsetIds: vi.fn().mockResolvedValue([]),
    getLazerLocalBeatmapsets: vi.fn().mockResolvedValue([])
  }
}))

vi.mock('../../src/services/collection/collectionService', () => ({
  collectionService: {
    resolveCollectionBeatmapsetIds: vi.fn(),
    resolveSelectedStableCollectionBeatmapMd5s: vi.fn().mockResolvedValue([])
  }
}))

vi.mock('../../src/services/database/databaseService', () => ({
  DatabaseService: {
    getInstance: () => ({
      hasSyncedData: () => false,
      getExistingBeatmapsetIds: () => new Set<number>()
    })
  }
}))

vi.mock('../../src/services/processDetector', () => ({
  isOsuProcessRunning: vi.fn().mockResolvedValue({ running: false })
}))

describe('Issue #16 Zero-Loss Backup & Deduplication Integration', () => {
  let tempRoot: string
  let osuRoot: string
  let songsPath: string

  beforeEach(() => {
    vi.clearAllMocks()
    tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'issue16-backup-integration-'))
    osuRoot = path.join(tempRoot, 'osu')
    songsPath = path.join(osuRoot, 'Songs')
    fs.mkdirSync(songsPath, { recursive: true })
    mockGetOsuStablePath.mockReturnValue(osuRoot)
    mockGetOsuLazerPath.mockReturnValue('')

    const createFolder = (name: string, osuBody: string): void => {
      const dir = path.join(songsPath, name)
      fs.mkdirSync(dir, { recursive: true })
      fs.writeFileSync(path.join(dir, 'diff.osu'), osuBody, 'utf-8')
    }

    // 1. Nekoha pure-ID folder
    createFolder(
      '111111',
      'osu file format v14\r\n[Metadata]\r\nBeatmapID:1111\r\nBeatmapSetID:111111\r\n'
    )
    // 2. BeatConnect / mirror "n" prefix folder
    createFolder(
      'n222222 Beatconnect Map',
      'osu file format v14\r\n[Metadata]\r\nBeatmapID:2222\r\nBeatmapSetID:222222\r\n'
    )
    // 3. Standard osu!stable folder
    createFolder(
      '333333 Standard Map',
      'osu file format v14\r\n[Metadata]\r\nBeatmapID:3333\r\nBeatmapSetID:333333\r\n'
    )
    // 4. False-positive "n"-prefixed unsubmitted local map
    createFolder(
      'n404 Unsubmitted',
      'osu file format v14\r\n[Metadata]\r\nBeatmapID:-1\r\nBeatmapSetID:-1\r\n'
    )
    // 5. Pure offline local map without ID
    createFolder('Pure Offline Map', 'osu file format v14\r\n[Metadata]\r\nTitle:Offline\r\n')
  })

  afterEach(() => {
    fs.rmSync(tempRoot, { recursive: true, force: true })
  })

  // TC-09: Zero-loss partition invariant between .bbak online IDs and local .osz export
  it('TC-09: partitions every Songs/ folder cleanly into either .bbak or local .osz with zero beatmaps dropped or duplicated', async () => {
    const bbakPath = path.join(tempRoot, 'backup-20261213.bbak')
    mockShowSaveDialog.mockResolvedValue({ filePath: bbakPath })

    const { exportService } = await import('../../src/services/exportService')

    const estimate = await exportService.estimateExportData({
      stable: true,
      lazer: false,
      backupOnlineIds: true,
      backupLocalBeatmaps: true,
      exportOutdatedAsOsz: false
    })

    expect(estimate.count).toBe(3)
    expect(estimate.localCount).toBe(2)

    const exportRes = await exportService.exportData({
      stable: true,
      lazer: false,
      backupOnlineIds: true,
      backupLocalBeatmaps: true,
      exportOutdatedAsOsz: false
    })

    expect(exportRes.success).toBe(true)
    expect(exportRes.count).toBe(3)
    expect(exportRes.local?.count).toBe(2)

    const bbakContent = fs.readFileSync(bbakPath, 'utf-8')
    const exportedIds = bbakContent
      .split(/\r?\n/)
      .map((line) => line.trim())
      .filter((line) => line.length > 0 && !line.startsWith('#'))

    expect(exportedIds).toEqual(['111111', '222222', '333333'])

    const localOutDir = path.join(tempRoot, 'backup-20261213')
    const exportedOszFiles = fs.readdirSync(localOutDir).sort()
    expect(exportedOszFiles).toEqual(['Pure Offline Map.osz', 'n404 Unsubmitted.osz'])
  })

  // TC-10: Fallback folder scan in getExistingBeatmapsetIds recognizes pure-ID and n-prefixed folders
  it('TC-10: recognizes pure-ID and verified n-prefixed folders as installed during removeFromStable fallback scan', async () => {
    const { getExistingBeatmapsetIds } = await import(
      '../../src/services/download/downloadTargetValidator'
    )

    const existing = await getExistingBeatmapsetIds({
      sources: ['Nekoha'],
      noVideo: false,
      threadCount: 2,
      removeFromStable: true,
      removeFromLazer: false
    })

    expect(existing.has(111111)).toBe(true)
    expect(existing.has(222222)).toBe(true)
    expect(existing.has(333333)).toBe(true)
    expect(existing.has(404)).toBe(false)
  })
})
