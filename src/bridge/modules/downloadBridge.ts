import { commands, events } from '@/bindings/tauri'
import type {
  DownloadRequest_Deserialize,
  EnqueueOptions_Deserialize,
  MirrorId
} from '@/bindings/tauri'
import {
  getBackupTimestamp,
  mapMirrorNameToId,
  mapQueueItemToTask,
  unwrap
} from '@/bridge/mappers'
import { DefaultBeatmapMirrors } from '@/config/beatmapMirrors'
import type {
  DownloadOptions,
  DownloadPushEvent,
  DownloadTask,
  ElectronApi,
  QueueRuntimeState,
  RecoveryState
} from '@/preload/electronApiTypes'

export function createDownloadBridge(): ElectronApi['download'] {
  const downloadListeners = new Set<(event: DownloadPushEvent) => void>()

  const emitDownloadEvent = (ev: DownloadPushEvent): void => {
    console.debug('[download.emitDownloadEvent]', ev.event, {
      listeners: downloadListeners.size
    })
    for (const listener of downloadListeners) {
      listener(ev)
    }
  }

  const fetchDownloadTasks = async (): Promise<DownloadTask[]> => {
    const queue = await unwrap(commands.getDownloadQueue())
    return queue.map(mapQueueItemToTask)
  }

  return {
    start: async (payload: {
      filePath: string
      options?: DownloadOptions
      downloadPath?: string
      setIds?: number[]
      setMetadata?: Array<{ id: number; title: string; artist: string; creator: string }>
    }): Promise<{ success: boolean; message?: string; enqueuedCount?: number }> => {
      console.info('[download.start] called', {
        filePath: payload.filePath,
        setIdsCount: payload.setIds?.length ?? 0,
        hasSetMetadata: Boolean(payload.setMetadata?.length),
        downloadPath: payload.downloadPath ?? null,
        options: payload.options ?? null
      })
      try {
        let items: DownloadRequest_Deserialize[] = []
        const hasExplicitSetIds = Boolean(payload.setIds && payload.setIds.length > 0)
        const targetFile = payload.filePath
          ? payload.filePath.toLowerCase().endsWith('.bbak')
            ? payload.filePath
            : `${payload.filePath.replace(/[\\/]+$/, '')}/manifest.bbak`
          : ''

        if (payload.setIds && payload.setIds.length > 0) {
          let previewSets: Array<{
            id: number
            title: string
            artist: string
            creator: string
          }> = payload.setMetadata ?? []
          if (previewSets.length === 0 && targetFile) {
            try {
              const preview = await unwrap(commands.inspectBbak(targetFile))
              previewSets = preview.sets
            } catch {
              previewSets = []
            }
          }
          const setMap = new Map(previewSets.map((s) => [s.id, s]))
          items = payload.setIds.map((id) => {
            const set = setMap.get(id)
            return {
              beatmapsetId: id,
              title: set?.title ?? null,
              artist: set?.artist ?? null,
              creator: set?.creator ?? null
            }
          })
        } else if (targetFile) {
          console.info('[download.start] inspecting manifest fallback:', targetFile)
          const preview = await unwrap(commands.inspectBbak(targetFile))
          const missingSetIds = preview.missingSetIds
          if (missingSetIds.length === 0) {
            console.info('[download.start] 0 missingSetIds from inspectBbak')
            return {
              success: true,
              enqueuedCount: 0,
              message: 'All beatmapsets are already installed'
            }
          }
          const setMap = new Map(preview.sets.map((s) => [s.id, s]))
          items = missingSetIds.map((id) => {
            const set = setMap.get(id)
            return {
              beatmapsetId: id,
              title: set?.title ?? null,
              artist: set?.artist ?? null,
              creator: set?.creator ?? null
            }
          })
        }

        if (items.length === 0) {
          console.info('[download.start] items.length === 0')
          return {
            success: true,
            enqueuedCount: 0,
            message: 'All beatmapsets are already installed'
          }
        }

        const mappedSources = payload.options?.sources
          ?.map(mapMirrorNameToId)
          .filter((m): m is MirrorId => m !== null)
        const enqueueOpts: EnqueueOptions_Deserialize = {
          downloadPath: payload.downloadPath || payload.options?.downloadPath || null,
          maxParallelDownloads: payload.options?.threadCount ?? null,
          noVideo: payload.options?.noVideo ?? null,
          waitForDownloadsOnPause: null,
          removeFromStable: payload.options?.removeFromStable ?? null,
          removeFromLazer: payload.options?.removeFromLazer ?? null,
          sources: mappedSources && mappedSources.length > 0 ? mappedSources : null
        }

        const res = await unwrap(
          commands.enqueueDownloads(items, hasExplicitSetIds, enqueueOpts)
        )
        const tasks = await fetchDownloadTasks()
        console.info('[download.start] enqueueDownloads result:', {
          enqueuedCount: res.enqueuedCount,
          skippedExistingCount: res.skippedExistingCount,
          skippedAlreadyQueued: res.skippedAlreadyQueued,
          tasksCount: tasks.length
        })
        if (tasks.length > 0) {
          emitDownloadEvent({ event: 'initialState', data: tasks })
        }
        return {
          success: true,
          enqueuedCount: tasks.length,
          message: `Enqueued ${res.enqueuedCount} beatmapsets (${res.skippedExistingCount} existing, ${res.skippedAlreadyQueued} already queued)`
        }
      } catch (err) {
        console.error('[download.start] Failed to start download queue:', err)
        return {
          success: false,
          message: err instanceof Error ? err.message : String(err)
        }
      }
    },
    control: async (action: 'pause' | 'resume' | 'stop'): Promise<{ success: boolean }> => {
      console.info('[download.control] action:', action)
      try {
        if (action === 'pause') {
          await unwrap(commands.pauseAllDownloads())
          emitDownloadEvent({ event: 'queuePaused', data: null })
        } else if (action === 'resume') {
          await unwrap(commands.resumeAllDownloads())
          emitDownloadEvent({ event: 'queueResumed', data: null })
        } else if (action === 'stop') {
          await unwrap(commands.clearAllDownloads())
          emitDownloadEvent({ event: 'queueCleared', data: null })
        }
        return { success: true }
      } catch (err) {
        console.error(`[download.control] action "${action}" failed:`, err)
        throw err
      }
    },
    getState: async (): Promise<{
      runtime: QueueRuntimeState
      recovery: RecoveryState
    }> => {
      const state = await unwrap(commands.getDownloadEngineState())
      return {
        runtime: state.runtime,
        recovery: state.recovery
      }
    },
    handleRecovery: async (action: 'resume' | 'discard'): Promise<{ success: boolean }> => {
      await unwrap(commands.handleDownloadRecovery(action === 'resume'))
      if (action === 'resume') {
        const tasks = await fetchDownloadTasks()
        emitDownloadEvent({ event: 'initialState', data: tasks })
        emitDownloadEvent({ event: 'queueResumed', data: null })
      } else {
        emitDownloadEvent({ event: 'queueCleared', data: null })
      }
      return { success: true }
    },
    getTasks: fetchDownloadTasks,
    retryFailed: async (): Promise<{ success: boolean; count: number }> => {
      const count = await unwrap(commands.retryFailedDownloads())
      if (count > 0) {
        const tasks = await fetchDownloadTasks()
        emitDownloadEvent({ event: 'initialState', data: tasks })
        emitDownloadEvent({ event: 'queueResumed', data: null })
      }
      return { success: true, count }
    },
    clearQueue: async (): Promise<{ success: boolean }> => {
      await unwrap(commands.clearAllDownloads())
      emitDownloadEvent({ event: 'queueCleared', data: null })
      return { success: true }
    },
    exportFailedBackup: async () => {
      try {
        const queue = await unwrap(commands.getDownloadQueue())
        const failedIds = queue
          .filter((q) => q.status === 'failed')
          .map((q) => q.beatmapsetId)
        if (failedIds.length === 0) {
          return { success: false, error: 'No failed downloads to export' }
        }
        const savePath = await unwrap(
          commands.selectSaveBackupFile(`osu!backup_failed_${getBackupTimestamp()}.bbak`)
        )
        if (!savePath) {
          return { success: false, error: 'cancelled' }
        }
        const res = await unwrap(
          commands.runUnifiedBackup({
            target: {
              mode: 'singleManifestFile',
              filePath: savePath
            },
            sourceClient: 'hybrid',
            includeBeatmaps: true,
            backupOnlineIds: true,
            backupLocalBeatmaps: false,
            backupSelectedMapReplays: false,
            includeOrphanedAndExportedReplays: false,
            selectedSetIds: failedIds,
            selectedSkinIds: null,
            includeCollections: false,
            mergeCollectionNames: false,
            selectedCollectionKeys: null
          })
        )
        return {
          success: true,
          count: res.summary.totalBeatmapsets,
          filePath: res.summary.outputPath,
          warnings: res.warnings
        }
      } catch (err) {
        return {
          success: false,
          error: err instanceof Error ? err.message : String(err)
        }
      }
    },
    onEvent: (listener: (event: DownloadPushEvent) => void) => {
      let active = true
      const unlistenFns: Array<() => void> = []
      const taskCache = new Map<number, DownloadTask>()
      downloadListeners.add(listener)

      events.downloadStatusEvent
        .listen((evt) => {
          if (!active) return
          const payload = evt.payload
          const task = mapQueueItemToTask(payload)
          taskCache.set(payload.beatmapsetId, task)

          if (payload.status === 'completed') {
            listener({ event: 'taskCompleted', data: task })
          } else if (payload.status === 'failed') {
            listener({ event: 'taskError', data: task })
          } else {
            listener({ event: 'taskUpdated', data: task })
          }
        })
        .then((fn) => {
          if (!active) fn()
          else unlistenFns.push(fn)
        })

      events.downloadProgressEvent
        .listen((evt) => {
          if (!active) return
          const p = evt.payload
          const existing = taskCache.get(p.beatmapsetId)
          const remainingTime =
            p.speedBytesPerSec > 0 && p.totalBytes > p.bytesDownloaded
              ? Math.round((p.totalBytes - p.bytesDownloaded) / p.speedBytesPerSec)
              : 0
          const updated: DownloadTask = existing
            ? {
                ...existing,
                status: 'downloading',
                progress: p.progress ?? 0,
                speed: p.speedBytesPerSec,
                remainingTime
              }
            : {
                id: String(p.beatmapsetId),
                beatmapsetId: String(p.beatmapsetId),
                mirror: DefaultBeatmapMirrors[0],
                noVideo: false,
                status: 'downloading',
                progress: p.progress ?? 0,
                speed: p.speedBytesPerSec,
                remainingTime,
                beatmapTitle: `BeatmapSet #${p.beatmapsetId}`
              }
          taskCache.set(p.beatmapsetId, updated)
          listener({ event: 'taskUpdated', data: updated })
        })
        .then((fn) => {
          if (!active) fn()
          else unlistenFns.push(fn)
        })

      events.downloadQueueCompletedEvent
        .listen((evt) => {
          if (!active) return
          const p = evt.payload
          listener({
            event: 'queueCompleted',
            data: {
              total: p.total,
              success: p.success,
              failed: p.failed,
              downloadPath: p.downloadPath ?? null,
              durationMs: p.durationMs
            }
          })
        })
        .then((fn) => {
          if (!active) fn()
          else unlistenFns.push(fn)
        })

      return () => {
        active = false
        downloadListeners.delete(listener)
        for (const fn of unlistenFns) fn()
      }
    }
  }
}
