import { beforeEach, describe, expect, it, vi } from 'vitest'
import path from 'path'

const mockExistsSync = vi.fn<(path: string) => boolean>()
const mockSchemaVersion = vi.fn<(path: string) => number>()
const mockOpen = vi.fn()

vi.mock('fs', () => ({
  default: {
    existsSync: (path: string) => mockExistsSync(path)
  }
}))

const mockGetOsuLazerPath = vi.fn(() => 'C:/osu')

vi.mock('../../src/services/settingsStore', () => ({
  getOsuLazerPath: () => mockGetOsuLazerPath(),
  getOsuLazerResolvedDataPath: () => null,
  setOsuLazerResolvedDataPath: () => {}
}))

vi.mock('realm', () => ({
  default: {
    schemaVersion: (path: string) => mockSchemaVersion(path),
    open: (config: unknown) => mockOpen(config)
  }
}))

describe('realmService', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mockGetOsuLazerPath.mockReturnValue('C:/osu')
    mockExistsSync.mockImplementation((target) => target.endsWith('client.realm'))
    mockSchemaVersion.mockReturnValue(1)
  })

  it('tracks beatmapset id scan summary for accepted and skipped records', async () => {
    mockOpen.mockResolvedValue({
      schema: [{ name: 'BeatmapSet' }],
      objects: () => [{ OnlineID: 101 }, { OnlineID: 0 }, { OnlineID: 'bad' }],
      isClosed: false,
      close: vi.fn()
    })

    const { realmService } = await import('../../src/services/realmService')
    const ids = await realmService.getBeatmapsetIds()

    expect(ids).toEqual([101])
    expect(realmService.getLastBeatmapsetIdScanSummary()).toEqual({
      processed: 3,
      accepted: 1,
      skippedInvalidOnlineId: 2
    })
  })

  it('tracks beatmap database scan summary for skipped missing md5 rows', async () => {
    mockOpen.mockResolvedValue({
      schema: [{ name: 'Beatmap' }],
      objects: () => [
        { MD5Hash: '', OnlineID: 11, BeatmapSet: { OnlineID: 21 } },
        { MD5Hash: 'abc', OnlineID: 12, BeatmapSet: { OnlineID: 22 } }
      ],
      isClosed: false,
      close: vi.fn()
    })

    const { realmService } = await import('../../src/services/realmService')
    const rows = await realmService.getBeatmapsForDatabase()

    expect(rows).toHaveLength(1)
    expect(realmService.getLastBeatmapDatabaseScanSummary()).toEqual({
      processed: 2,
      accepted: 1,
      skippedMissingMd5: 1
    })
  })

  it('getRealmPath returns file path when client.realm exists', async () => {
    const { realmService } = await import('../../src/services/realmService')
    const realmPath = realmService.getRealmPath()
    expect(realmPath).toBe(path.join('C:/osu', 'client.realm'))
  })

  it('getRealmPath returns null when osuLazerPath is not configured', async () => {
    mockGetOsuLazerPath.mockReturnValue('')
    const { realmService } = await import('../../src/services/realmService')
    const realmPath = realmService.getRealmPath()
    expect(realmPath).toBeNull()
  })

  it('getRealmPath returns null when client.realm file does not exist', async () => {
    mockExistsSync.mockReturnValue(false)
    const { realmService } = await import('../../src/services/realmService')
    const realmPath = realmService.getRealmPath()
    expect(realmPath).toBeNull()
  })

  it('excludes outdated or locally modified beatmapsets when excludeOutdatedOrModified is true', async () => {
    mockOpen.mockResolvedValue({
      schema: [{ name: 'BeatmapSet' }],
      objects: () => [
        {
          OnlineID: 100,
          Beatmaps: [{ OnlineID: 1001, Status: 1, MD5Hash: 'aaa', OnlineMD5Hash: 'aaa' }]
        },
        {
          OnlineID: 200,
          Beatmaps: [{ OnlineID: 2001, Status: -3, MD5Hash: 'bbb', OnlineMD5Hash: 'bbb' }]
        },
        {
          OnlineID: 300,
          Beatmaps: [{ OnlineID: 3001, Status: 1, MD5Hash: 'old_hash', OnlineMD5Hash: 'new_hash' }]
        },
        {
          OnlineID: 400,
          Beatmaps: [
            { OnlineID: 4001, Status: 1, MD5Hash: 'ccc', OnlineMD5Hash: 'ccc' },
            { OnlineID: -1, Status: 0, MD5Hash: 'custom_diff' }
          ]
        }
      ],
      isClosed: false,
      close: vi.fn()
    })

    const { realmService } = await import('../../src/services/realmService')
    const ids = await realmService.getBeatmapsetIds({ excludeOutdatedOrModified: true })

    expect(ids).toEqual([100])
  })

  it('returns outdated or modified online beatmapsets in getLazerLocalBeatmapsets when requested', async () => {
    mockOpen.mockResolvedValue({
      schema: [{ name: 'BeatmapSet' }],
      objects: () => [
        {
          ID: 'uuid-local-1',
          OnlineID: -1,
          Beatmaps: [{ Metadata: { Title: 'Local Song', Artist: 'Mapper' } }],
          Files: [{ Filename: 'local.osu', File: { Hash: 'hash1' } }]
        },
        {
          ID: 'uuid-clean-online',
          OnlineID: 100,
          Beatmaps: [
            {
              OnlineID: 1001,
              Status: 1,
              MD5Hash: 'same',
              OnlineMD5Hash: 'same',
              Metadata: { Title: 'Clean Song', Artist: 'Artist A' }
            }
          ],
          Files: [{ Filename: 'clean.osu', File: { Hash: 'hash2' } }]
        },
        {
          ID: 'uuid-outdated-online',
          OnlineID: 250,
          Beatmaps: [
            {
              OnlineID: 2501,
              Status: 0,
              MD5Hash: 'local_v1',
              OnlineMD5Hash: 'server_v2',
              Metadata: { Title: 'Outdated Song', Artist: 'Artist B' }
            }
          ],
          Files: [{ Filename: 'outdated.osu', File: { Hash: 'hash3' } }]
        }
      ],
      isClosed: false,
      close: vi.fn()
    })

    const { realmService } = await import('../../src/services/realmService')

    const outdatedOnly = await realmService.getLazerLocalBeatmapsets({ includeOnly: 'outdated' })
    expect(outdatedOnly).toEqual([
      {
        id: 'uuid-outdated-online',
        onlineId: 250,
        isOutdatedOrModified: true,
        title: 'Outdated Song',
        artist: 'Artist B',
        files: [{ filename: 'outdated.osu', hash: 'hash3' }]
      }
    ])

    const both = await realmService.getLazerLocalBeatmapsets({ includeOnly: 'both' })
    expect(both).toHaveLength(2)
    expect(both.map((b) => b.id)).toEqual(['uuid-local-1', 'uuid-outdated-online'])
  })
})
