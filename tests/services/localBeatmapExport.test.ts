import fs from 'fs'
import os from 'os'
import path from 'path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const mockGetOsuStablePath = vi.fn<() => string>()

vi.mock('../../src/services/settingsStore', () => ({
  getOsuStablePath: () => mockGetOsuStablePath()
}))

describe('localBeatmapExport', () => {
  let tempRoot: string
  let osuRoot: string
  let songsPath: string

  beforeEach(() => {
    tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'local-beatmap-export-'))
    osuRoot = path.join(tempRoot, 'osu')
    songsPath = path.join(osuRoot, 'Songs')
    fs.mkdirSync(songsPath, { recursive: true })
    mockGetOsuStablePath.mockReturnValue(osuRoot)
  })

  afterEach(() => {
    vi.clearAllMocks()
    fs.rmSync(tempRoot, { recursive: true, force: true })
  })

  it('exports only stable folders without beatmapset ids that contain osu files', async () => {
    const onlineFolder = path.join(songsPath, '123 Artist - Online')
    const localFolder = path.join(songsPath, 'Artist - Local')
    const noOsuFolder = path.join(songsPath, 'Artist - Missing Osu')
    const outputDirectory = path.join(tempRoot, 'backup-20260806-local-osz')

    fs.mkdirSync(onlineFolder)
    fs.writeFileSync(path.join(onlineFolder, 'online.osu'), 'osu file format v14')

    fs.mkdirSync(localFolder)
    fs.writeFileSync(path.join(localFolder, 'local.osu'), 'osu file format v14')
    fs.writeFileSync(path.join(localFolder, 'audio.mp3'), 'audio')

    fs.mkdirSync(noOsuFolder)
    fs.writeFileSync(path.join(noOsuFolder, 'cover.jpg'), 'cover')

    const { localBeatmapExport } = await import('../../src/services/localBeatmapExport')
    const scan = localBeatmapExport.scanStableLocalBeatmaps()
    const result = localBeatmapExport.exportStableLocalBeatmaps({
      stable: true,
      outputDirectory
    })

    expect(scan).toEqual({
      count: 1,
      skipped: {
        withBeatmapsetId: 1,
        withoutOsuFile: 1,
        withoutMatchingCollectionMd5: 0
      }
    })
    expect(result).toEqual({
      success: true,
      count: 1,
      outputPath: outputDirectory,
      skipped: {
        withBeatmapsetId: 1,
        withoutOsuFile: 1,
        withoutMatchingCollectionMd5: 0
      }
    })

    const oszPath = path.join(outputDirectory, 'Artist - Local.osz')
    expect(fs.existsSync(oszPath)).toBe(true)
    expect(fs.existsSync(path.join(outputDirectory, '123 Artist - Online.osz'))).toBe(false)
    expect(fs.existsSync(path.join(outputDirectory, 'Artist - Missing Osu.osz'))).toBe(false)

    const oszContent = fs.readFileSync(oszPath)
    expect(oszContent.readUInt32LE(0)).toBe(0x04034b50)
    expect(oszContent.includes(Buffer.from('local.osu'))).toBe(true)
    expect(oszContent.includes(Buffer.from('audio.mp3'))).toBe(true)
  })

  it('filters local beatmaps by collection MD5 hashes when specified', async () => {
    const crypto = await import('crypto')
    const localFolder = path.join(songsPath, 'Artist - LocalMap')
    fs.mkdirSync(localFolder)
    const osuContent = 'osu file format v14\r\nTitle:Test'
    fs.writeFileSync(path.join(localFolder, 'test.osu'), osuContent)

    const expectedMd5 = crypto.createHash('md5').update(osuContent).digest('hex')
    const { localBeatmapExport } = await import('../../src/services/localBeatmapExport')

    // 1. Scan with non-matching MD5
    const scanMismatch = localBeatmapExport.scanStableLocalBeatmaps([
      '00000000000000000000000000000000'
    ])
    expect(scanMismatch.count).toBe(0)
    expect(scanMismatch.skipped.withoutMatchingCollectionMd5).toBe(1)

    // 2. Scan with matching MD5
    const scanMatch = localBeatmapExport.scanStableLocalBeatmaps([expectedMd5])
    expect(scanMatch.count).toBe(1)
    expect(scanMatch.skipped.withoutMatchingCollectionMd5).toBe(0)
  })

  it('detects and exports outdated or locally modified beatmap folders with ID prefixes', async () => {
    const cleanOnlineFolder = path.join(songsPath, '100 Artist - CleanOnline')
    const modifiedPracticeFolder = path.join(songsPath, '200 Artist - HasPracticeDiff')
    const mismatchedSetIdFolder = path.join(songsPath, '1985 Bowling For Soup')
    const pureLocalFolder = path.join(songsPath, 'Artist - PureLocal')
    const outputDirectory = path.join(tempRoot, 'backup-outdated-osz')

    fs.mkdirSync(cleanOnlineFolder)
    fs.writeFileSync(
      path.join(cleanOnlineFolder, 'normal.osu'),
      'osu file format v14\r\n[Metadata]\r\nBeatmapID:1001\r\nBeatmapSetID:100\r\n'
    )

    fs.mkdirSync(modifiedPracticeFolder)
    fs.writeFileSync(
      path.join(modifiedPracticeFolder, 'insane.osu'),
      'osu file format v14\r\n[Metadata]\r\nBeatmapID:2001\r\nBeatmapSetID:200\r\n'
    )
    fs.writeFileSync(
      path.join(modifiedPracticeFolder, 'practice_1.2x.osu'),
      'osu file format v14\r\n[Metadata]\r\nBeatmapID:0\r\nBeatmapSetID:200\r\n'
    )

    fs.mkdirSync(mismatchedSetIdFolder)
    fs.writeFileSync(
      path.join(mismatchedSetIdFolder, 'unsubmitted.osu'),
      'osu file format v14\r\n[Metadata]\r\nBeatmapID:-1\r\nBeatmapSetID:-1\r\n'
    )

    fs.mkdirSync(pureLocalFolder)
    fs.writeFileSync(path.join(pureLocalFolder, 'local.osu'), 'osu file format v14\r\n')

    const { localBeatmapExport } = await import('../../src/services/localBeatmapExport')

    // 1. Outdated-only mode
    const outdatedScan = localBeatmapExport.scanStableBeatmapFolders({ mode: 'outdated' })
    expect(outdatedScan).toEqual({
      count: 2,
      localCount: 0,
      outdatedCount: 2,
      outdatedBeatmapsetIds: [200, 1985],
      skipped: {
        withBeatmapsetId: 1,
        withoutOsuFile: 0,
        withoutMatchingCollectionMd5: 0
      }
    })

    // 2. Both mode (pure local + outdated/modified)
    const bothScan = localBeatmapExport.scanStableBeatmapFolders({ mode: 'both' })
    expect(bothScan).toEqual({
      count: 3,
      localCount: 1,
      outdatedCount: 2,
      outdatedBeatmapsetIds: [200, 1985],
      skipped: {
        withBeatmapsetId: 1,
        withoutOsuFile: 0,
        withoutMatchingCollectionMd5: 0
      }
    })

    const exportResult = localBeatmapExport.exportStableLocalBeatmaps({
      stable: true,
      outputDirectory,
      mode: 'both'
    })
    expect(exportResult.success).toBe(true)
    expect(exportResult.count).toBe(3)
    expect(exportResult.outdatedCount).toBe(2)
    expect(fs.existsSync(path.join(outputDirectory, '200 Artist - HasPracticeDiff.osz'))).toBe(true)
    expect(fs.existsSync(path.join(outputDirectory, '1985 Bowling For Soup.osz'))).toBe(true)
    expect(fs.existsSync(path.join(outputDirectory, 'Artist - PureLocal.osz'))).toBe(true)
    expect(fs.existsSync(path.join(outputDirectory, '100 Artist - CleanOnline.osz'))).toBe(false)
  })

  it('preserves onlineId prefix when exporting outdated Lazer beatmapsets to .osz', async () => {
    const lazerRoot = path.join(tempRoot, 'lazer')
    const hash = 'abcdef1234567890abcdef1234567890abcdef1234567890abcdef1234567890'
    const hashedFileDir = path.join(lazerRoot, 'files', 'a', 'ab')
    fs.mkdirSync(hashedFileDir, { recursive: true })
    fs.writeFileSync(path.join(hashedFileDir, hash), 'osu file format v14')

    const outputDirectory = path.join(tempRoot, 'lazer-out')
    const { localBeatmapExport } = await import('../../src/services/localBeatmapExport')

    const result = localBeatmapExport.exportLazerLocalBeatmaps(
      [
        {
          id: '11223344-5566-7788-99aa-bbccddeeff00',
          onlineId: 555666,
          isOutdatedOrModified: true,
          artist: 'Camellia',
          title: 'Exit This Earths Atomosphere',
          files: [{ filename: 'map.osu', hash }]
        }
      ],
      lazerRoot,
      outputDirectory
    )

    expect(result.success).toBe(true)
    expect(result.count).toBe(1)
    expect(result.outdatedCount).toBe(1)
    expect(
      fs.existsSync(
        path.join(outputDirectory, '555666 Camellia - Exit This Earths Atomosphere.osz')
      )
    ).toBe(true)
  })

  it('correctly uses online metadata and preferIdForUpstreamUpdated in isStableFolderOutdatedOrModified', async () => {
    const { isStableFolderOutdatedOrModified } = await import(
      '../../src/services/localBeatmapExport'
    )

    const folderPath = path.join(songsPath, '777 Test Artist - Upstream Updated')
    fs.mkdirSync(folderPath)
    const osuPath = path.join(folderPath, 'test.osu')
    fs.writeFileSync(
      osuPath,
      'osu file format v14\n[Metadata]\nVersion:Normal\nBeatmapID:7771\nBeatmapSetID:777\n[HitObjects]\n'
    )

    const onlinePendingMeta = new Map([
      [
        777,
        {
          beatmapsetId: 777,
          status: 0,
          lastUpdated: '2024-05-01T00:00:00Z',
          diffs: [{ beatmapId: 7771, diffName: 'Normal', md5: 'different-online-md5' }]
        }
      ]
    ])

    const resPreferId = isStableFolderOutdatedOrModified(
      777,
      [osuPath],
      null,
      onlinePendingMeta,
      true
    )
    expect(resPreferId).toBe(false)

    const resExportOsz = isStableFolderOutdatedOrModified(
      777,
      [osuPath],
      null,
      onlinePendingMeta,
      false
    )
    expect(resExportOsz).toBe(true)
  })
})
