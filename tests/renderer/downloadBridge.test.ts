import { describe, it, expect, vi, beforeEach } from 'vitest'
import { DefaultBeatmapMirrors } from '../../src/config/beatmapMirrors'
import type { QueueItem_Serialize } from '../../src/bindings/tauri'

const mockInvoke = vi.fn()
const mockEmit = vi.fn()
const mockListen = vi.fn().mockResolvedValue(() => {})

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => mockInvoke(...args)
}))

vi.mock('@tauri-apps/api/event', () => ({
  emit: (...args: unknown[]) => mockEmit(...args),
  listen: (...args: unknown[]) => mockListen(...args)
}))

vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({
    minimize: vi.fn(),
    toggleMaximize: vi.fn(),
    close: vi.fn(),
    isMaximized: vi.fn().mockResolvedValue(false),
    onResized: vi.fn().mockResolvedValue(() => {})
  })
}))

import {
  initTauriBridge,
  mapMirrorIdToName,
  mapMirrorNameToId,
  mapQueueItemToTask
} from '../../src/bridge/tauriBridge'

describe('Download Beatmap Bridge & Mirror Parity', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    Object.defineProperty(globalThis, 'window', {
      value: globalThis,
      writable: true,
      configurable: true
    })
    initTauriBridge()
  })

  it('includes all 6 community mirrors in DefaultBeatmapMirrors', () => {
    const names = DefaultBeatmapMirrors.map((m) => m.name)
    expect(names).toHaveLength(6)
    expect(names).toEqual(
      expect.arrayContaining([
        'catboy.best',
        'NeriNyan',
        'osu.direct',
        'Nekoha',
        'Sayobot',
        'BeatConnect'
      ])
    )
  })

  it('maps mirror names and MirrorId enums symmetrically', () => {
    expect(mapMirrorNameToId('Nekoha')).toBe('nekoha')
    expect(mapMirrorNameToId('Sayobot')).toBe('sayobot')
    expect(mapMirrorNameToId('osu.direct')).toBe('osu-direct')
    expect(mapMirrorIdToName('nekoha')).toBe('Nekoha')
    expect(mapMirrorIdToName('sayobot')).toBe('Sayobot')
    expect(mapMirrorIdToName('catboy')).toBe('catboy.best')
  })

  it('maps paused and queued items to waiting (never error) and preserves filePath & lastUsedMirror', () => {
    const baseItem: QueueItem_Serialize = {
      beatmapsetId: 123456,
      title: 'Freedom Dive',
      artist: 'xi',
      creator: 'Nakagawa-Kanon',
      status: 'paused',
      progress: 40,
      bytesDownloaded: 4000,
      totalBytes: 10000,
      speedBytesPerSec: 0,
      currentMirror: 'nekoha',
      retries: 0,
      errorMessage: null,
      queuedAt: 1700000000,
      fileName: null,
      filePath: null,
      lastUsedMirror: null
    }

    const pausedTask = mapQueueItemToTask(baseItem)
    expect(pausedTask.status).toBe('waiting')
    expect(pausedTask.beatmapTitle).toBe('xi - Freedom Dive')
    expect(pausedTask.assignedMirror).toBe('Nekoha')

    const completedTask = mapQueueItemToTask({
      ...baseItem,
      status: 'completed',
      progress: 100,
      fileName: '123456 xi - Freedom Dive.osz',
      filePath: 'D:/Downloads/123456 xi - Freedom Dive.osz',
      lastUsedMirror: 'sayobot',
      currentMirror: 'sayobot'
    })
    expect(completedTask.status).toBe('completed')
    expect(completedTask.fileName).toBe('123456 xi - Freedom Dive.osz')
    expect(completedTask.filePath).toBe('D:/Downloads/123456 xi - Freedom Dive.osz')
    expect(completedTask.lastUsedMirror).toBe('Sayobot')

    const failedTask = mapQueueItemToTask({
      ...baseItem,
      status: 'failed',
      errorMessage: 'HTTP 404'
    })
    expect(failedTask.status).toBe('error')
    expect(failedTask.error).toBe('HTTP 404')
  })

  it('forwards EnqueueOptions and manifest metadata in download.start', async () => {
    mockInvoke.mockImplementation((cmd: string) => {
      if (cmd === 'inspect_bbak') {
        return Promise.resolve({
          version: 3,
          totalSets: 1,
          totalCollections: 0,
          installedCount: 0,
          missingCount: 1,
          missingSetIds: [98765],
          sets: [
            {
              id: 98765,
              title: 'Blue Zenith',
              artist: 'xi',
              creator: 'Asphyxia',
              status: 'ranked',
              beatmapCount: 2
            }
          ]
        })
      }
      if (cmd === 'enqueue_downloads') {
        return Promise.resolve({
          enqueuedCount: 1,
          skippedExistingCount: 0,
          skippedAlreadyQueued: 0
        })
      }
      if (cmd === 'get_download_queue') {
        return Promise.resolve([])
      }
      return Promise.resolve(null)
    })

    const res = await window.electronAPI.download.start({
      filePath: 'C:/backups/test.bbak',
      downloadPath: 'D:/OsuMaps',
      setIds: [98765],
      options: {
        threadCount: 5,
        sources: ['osu.direct', 'Nekoha', 'Sayobot'],
        noVideo: true,
        removeFromStable: true,
        removeFromLazer: false
      }
    })

    expect(res.success).toBe(true)
    expect(mockInvoke).toHaveBeenCalledWith('enqueue_downloads', {
      items: [
        {
          beatmapsetId: 98765,
          title: 'Blue Zenith',
          artist: 'xi',
          creator: 'Asphyxia'
        }
      ],
      skipInstalledCheck: true,
      options: {
        downloadPath: 'D:/OsuMaps',
        maxParallelDownloads: 5,
        noVideo: true,
        waitForDownloadsOnPause: null,
        removeFromStable: true,
        removeFromLazer: false,
        sources: ['osu-direct', 'nekoha', 'sayobot']
      }
    })
  })

  it('routes retryFailed, getState, and handleRecovery to dedicated Rust commands', async () => {
    mockInvoke.mockImplementation((cmd: string) => {
      if (cmd === 'retry_failed_downloads') return Promise.resolve(3)
      if (cmd === 'get_download_queue') return Promise.resolve([])
      if (cmd === 'get_download_engine_state') {
        return Promise.resolve({
          runtime: {
            hasQueue: false,
            isPaused: false,
            taskCount: 0,
            waitingCount: 0,
            downloadingCount: 0
          },
          recovery: {
            canResume: true,
            queueId: 'main',
            taskCount: 4,
            waitingCount: 4,
            downloadingCount: 0,
            snapshotUpdatedAt: 1700000000
          }
        })
      }
      if (cmd === 'handle_download_recovery') return Promise.resolve(true)
      return Promise.resolve(null)
    })

    const retryRes = await window.electronAPI.download.retryFailed()
    expect(retryRes).toEqual({ success: true, count: 3 })
    expect(mockInvoke).toHaveBeenCalledWith('retry_failed_downloads')

    const stateRes = await window.electronAPI.download.getState()
    expect(stateRes.recovery.canResume).toBe(true)
    expect(stateRes.recovery.taskCount).toBe(4)

    await window.electronAPI.download.handleRecovery('resume')
    expect(mockInvoke).toHaveBeenCalledWith('handle_download_recovery', { resume: true })
  })

  it('uses provided setMetadata directly in download.start without calling inspect_bbak', async () => {
    mockInvoke.mockImplementation((cmd: string) => {
      if (cmd === 'enqueue_downloads') {
        return Promise.resolve({
          enqueuedCount: 1,
          skippedExistingCount: 0,
          skippedAlreadyQueued: 0
        })
      }
      if (cmd === 'get_download_queue') {
        return Promise.resolve([])
      }
      return Promise.resolve(null)
    })

    const res = await window.electronAPI.download.start({
      filePath: 'C:/backups/bundle_folder',
      setIds: [424242],
      setMetadata: [
        {
          id: 424242,
          title: 'Galaxy Collapse',
          artist: 'Kurokotei',
          creator: 'Doomsday is Bad'
        }
      ],
      options: {
        threadCount: 3,
        sources: ['osu.direct'],
        noVideo: true,
        removeFromStable: false,
        removeFromLazer: false
      }
    })

    expect(res.success).toBe(true)
    expect(mockInvoke).not.toHaveBeenCalledWith('inspect_bbak', expect.anything())
    expect(mockInvoke).toHaveBeenCalledWith('enqueue_downloads', {
      items: [
        {
          beatmapsetId: 424242,
          title: 'Galaxy Collapse',
          artist: 'Kurokotei',
          creator: 'Doomsday is Bad'
        }
      ],
      skipInstalledCheck: true,
      options: expect.objectContaining({
        noVideo: true,
        sources: ['osu-direct']
      })
    })
  })
})
