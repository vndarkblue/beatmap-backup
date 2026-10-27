import { getOsuStablePath, getOsuLazerPath } from './settingsStore'
import { getStableSongsPath } from './pathAutoDetect'
import { realmService } from './realmService'
import { is } from '../utils/env'
import path from 'path'
import fs from 'fs'
import { collectionService } from './collection/collectionService'
import {
  localBeatmapExport,
  type StableFolderBreakdownScanResult,
  type StableLocalIncludeMode
} from './localBeatmapExport'
import { atomicWriteFile } from '../utils/fileUtils'
import {
  buildBackupFileName,
  buildLocalOszDirectoryName,
  getBackupBaseNameFromFilePath
} from './backupNaming'
import type { CollectionMergeMode } from './collection/types'
import type { LocalExportProgress } from '../preload/electronApiTypes'
import type { LazerLocalBeatmapset } from './realmService'

export interface ExportOptions {
  stable: boolean
  lazer: boolean
  backupOnlineIds?: boolean
  backupLocalBeatmaps?: boolean
  preferIdForUpstreamUpdated?: boolean
  exportOutdatedAsOsz?: boolean
  backupByCollection?: boolean
  collectionMergeMode?: CollectionMergeMode
  selectedCollections?: string[]
}

export interface ExportResult {
  success: boolean
  count: number
  outputPath: string
  stats?: {
    resolved: number
    pendingSync: number
    missingLocal: number
    apiNotFound: number
  }
  local?: {
    count: number
    outdatedCount?: number
    outputPath: string
    skipped: {
      withBeatmapsetId: number
      withoutOsuFile: number
      withoutMatchingCollectionMd5: number
    }
  }
  localLazer?: {
    count: number
    outdatedCount?: number
    outputPath: string
    skipped: {
      noExportableFiles: number
      totalMissingFiles: number
    }
  }
  error?: string
}

export interface ExportEstimateResult {
  count: number
  estimatedBytes: number
  localCount?: number
  outdatedCount?: number
}

interface StableFolderScanSummary {
  processedFolders: number
  matchedIds: number
  skippedInvalidNames: number
}

let lastStableFolderScanSummary: StableFolderScanSummary = {
  processedFolders: 0,
  matchedIds: 0,
  skippedInvalidNames: 0
}

const buildBackupContent = (ids: number[], options: ExportOptions): string => {
  const header = `# Beatmap Backup File
# Format: One beatmapset ID per line
# Created: ${new Date().toISOString()}
# Total beatmaps: ${ids.length}
# Source: ${options.stable ? 'Stable' : ''}${options.stable && options.lazer ? ' + ' : ''}${options.lazer ? 'Lazer' : ''}

`
  return header + ids.join('\n')
}

const wantsOnlineBackup = (options: ExportOptions): boolean => options.backupOnlineIds !== false

const wantsLocalOszBackup = (options: ExportOptions): boolean =>
  Boolean(options.backupLocalBeatmaps || options.exportOutdatedAsOsz)

const shouldDemoteOutdatedBeatmaps = (options: ExportOptions): boolean =>
  options.exportOutdatedAsOsz !== false &&
  Boolean(options.backupLocalBeatmaps || options.exportOutdatedAsOsz)

const resolveLocalIncludeMode = (options: ExportOptions): StableLocalIncludeMode => {
  if (options.exportOutdatedAsOsz === false) return 'local'
  if (options.backupLocalBeatmaps) return 'both'
  if (options.exportOutdatedAsOsz) return 'outdated'
  return 'local'
}

const scanStableBeatmapsetIds = (songsPath: string): number[] => {
  const summary: StableFolderScanSummary = {
    processedFolders: 0,
    matchedIds: 0,
    skippedInvalidNames: 0
  }
  const ids: number[] = []
  const folders = fs.readdirSync(songsPath)
  for (const folder of folders) {
    summary.processedFolders += 1
    const match = folder.match(/^(\d+)\s/)
    if (!match) {
      summary.skippedInvalidNames += 1
      continue
    }
    const id = parseInt(match[1])
    if (isNaN(id)) {
      summary.skippedInvalidNames += 1
      continue
    }
    summary.matchedIds += 1
    ids.push(id)
  }
  lastStableFolderScanSummary = summary
  return ids
}

export const exportService = {
  getLastStableFolderScanSummary(): StableFolderScanSummary {
    return { ...lastStableFolderScanSummary }
  },

  async estimateExportData(options: ExportOptions): Promise<ExportEstimateResult> {
    const beatmapsetIds: number[] = []
    const demotedBeatmapsetIds = new Set<number>()
    let stableLocal = 0
    let stableOutdated = 0
    let lazerLocal = 0
    let lazerOutdated = 0

    if (wantsLocalOszBackup(options)) {
      const includeMode = resolveLocalIncludeMode(options)
      if (options.stable) {
        if (shouldDemoteOutdatedBeatmaps(options)) {
          const breakdown = localBeatmapExport.scanStableBeatmapFolders({
            mode: includeMode,
            preferIdForUpstreamUpdated: options.preferIdForUpstreamUpdated ?? true
          })
          stableLocal = breakdown.localCount
          stableOutdated = breakdown.outdatedCount
          for (const id of breakdown.outdatedBeatmapsetIds) {
            demotedBeatmapsetIds.add(id)
          }
        } else {
          stableLocal = localBeatmapExport.scanStableLocalBeatmaps().count
        }
      }
      if (options.lazer) {
        if (shouldDemoteOutdatedBeatmaps(options)) {
          const beatmapsets = await realmService.getLazerLocalBeatmapsets({
            includeOnly: includeMode,
            preferIdForUpstreamUpdated: options.preferIdForUpstreamUpdated ?? true
          })
          for (const b of beatmapsets) {
            if (b.isOutdatedOrModified) {
              lazerOutdated += 1
              if (typeof b.onlineId === 'number') {
                demotedBeatmapsetIds.add(b.onlineId)
              }
            } else {
              lazerLocal += 1
            }
          }
        } else {
          const beatmapsets = await realmService.getLazerLocalBeatmapsets()
          lazerLocal = beatmapsets.length
        }
      }
    }

    if (wantsOnlineBackup(options)) {
      if (options.backupByCollection) {
        const resolved = await collectionService.resolveCollectionBeatmapsetIds({
          stable: options.stable,
          lazer: options.lazer,
          mergeMode: options.collectionMergeMode ?? 'merge',
          selectedKeys: options.selectedCollections ?? []
        })
        beatmapsetIds.push(...resolved.ids)
      } else if (options.stable) {
        const osuStablePath = getOsuStablePath()
        if (!osuStablePath) {
          throw new Error('Osu stable path not set')
        }
        const songsPath = getStableSongsPath(osuStablePath)
        if (!fs.existsSync(songsPath)) {
          throw new Error('Songs directory not found')
        }
        beatmapsetIds.push(...scanStableBeatmapsetIds(songsPath))
      }

      if (!options.backupByCollection && options.lazer) {
        const lazerIds = await realmService.getBeatmapsetIds(
          shouldDemoteOutdatedBeatmaps(options)
            ? {
                excludeOutdatedOrModified: true,
                preferIdForUpstreamUpdated: options.preferIdForUpstreamUpdated ?? true
              }
            : undefined
        )
        beatmapsetIds.push(...lazerIds)
      }
    }

    const uniqueIds = Array.from(new Set(beatmapsetIds))
      .filter((id) => !demotedBeatmapsetIds.has(id))
      .sort((a, b) => a - b)
    const estimatedBytes = Buffer.byteLength(buildBackupContent(uniqueIds, options), 'utf-8')

    const localCount = options.backupLocalBeatmaps
      ? stableLocal + stableOutdated + lazerLocal + lazerOutdated
      : undefined
    const outdatedCount = options.exportOutdatedAsOsz ? stableOutdated + lazerOutdated : undefined

    return {
      count: uniqueIds.length,
      estimatedBytes,
      ...(localCount !== undefined && { localCount }),
      ...(outdatedCount !== undefined && { outdatedCount })
    }
  },

  async exportData(
    options: ExportOptions,
    onProgress?: (progress: LocalExportProgress) => void
  ): Promise<ExportResult> {
    if (is.dev) console.log('exportService.exportData called with options:', options)
    try {
      const { dialog } = await import('electron')
      const beatmapsetIds: number[] = []
      const demotedBeatmapsetIds = new Set<number>()
      let collectionStats: ExportResult['stats'] | undefined
      let stableCollectionBeatmapMd5s: string[] | undefined
      const shouldWriteOnlineBackup = wantsOnlineBackup(options)
      const shouldWriteLocalOsz = wantsLocalOszBackup(options)
      const localIncludeMode = resolveLocalIncludeMode(options)

      let defaultPath = ''

      if (shouldWriteOnlineBackup && options.backupByCollection) {
        const resolved = await collectionService.resolveCollectionBeatmapsetIds({
          stable: options.stable,
          lazer: options.lazer,
          mergeMode: options.collectionMergeMode ?? 'merge',
          selectedKeys: options.selectedCollections ?? []
        })
        beatmapsetIds.push(...resolved.ids)
        defaultPath = resolved.defaultFileName
        collectionStats = resolved.stats
        stableCollectionBeatmapMd5s = resolved.stableBeatmapMd5s
      } else if (shouldWriteOnlineBackup && options.stable) {
        if (is.dev) console.log('Processing stable beatmaps...')
        const osuStablePath = getOsuStablePath()
        if (is.dev) console.log('Osu stable path:', osuStablePath)
        if (!osuStablePath) {
          throw new Error('Osu stable path not set')
        }

        const songsPath = getStableSongsPath(osuStablePath)
        if (is.dev) console.log('Songs path:', songsPath)
        if (!fs.existsSync(songsPath)) {
          throw new Error('Songs directory not found')
        }

        const stableIds = scanStableBeatmapsetIds(songsPath)
        if (is.dev) {
          console.log(
            'Found',
            exportService.getLastStableFolderScanSummary().processedFolders,
            'folders in Songs directory'
          )
          console.log('Found', beatmapsetIds.length + stableIds.length, 'stable beatmapset IDs')
        }
        beatmapsetIds.push(...stableIds)
      }

      if (shouldWriteOnlineBackup && !options.backupByCollection && options.lazer) {
        if (is.dev) console.log('Processing lazer beatmaps...')
        const lazerIds = await realmService.getBeatmapsetIds(
          shouldDemoteOutdatedBeatmaps(options)
            ? {
                excludeOutdatedOrModified: true,
                preferIdForUpstreamUpdated: options.preferIdForUpstreamUpdated ?? true
              }
            : undefined
        )
        if (is.dev) console.log('Found', lazerIds.length, 'lazer beatmapset IDs')
        beatmapsetIds.push(...lazerIds)
      }

      let stableScanBreakdown: StableFolderBreakdownScanResult | undefined
      let lazerLocalBeatmapsets: LazerLocalBeatmapset[] = []

      if (shouldDemoteOutdatedBeatmaps(options)) {
        if (options.stable) {
          if (options.backupByCollection && !stableCollectionBeatmapMd5s) {
            stableCollectionBeatmapMd5s =
              await collectionService.resolveSelectedStableCollectionBeatmapMd5s({
                stable: options.stable,
                lazer: options.lazer,
                mergeMode: options.collectionMergeMode ?? 'merge',
                selectedKeys: options.selectedCollections ?? []
              })
          }
          stableScanBreakdown = localBeatmapExport.scanStableBeatmapFolders({
            beatmapMd5s: options.backupByCollection
              ? (stableCollectionBeatmapMd5s ?? [])
              : undefined,
            mode: localIncludeMode,
            preferIdForUpstreamUpdated: options.preferIdForUpstreamUpdated ?? true
          })
          for (const id of stableScanBreakdown.outdatedBeatmapsetIds) {
            demotedBeatmapsetIds.add(id)
          }
        }
        if (options.lazer) {
          lazerLocalBeatmapsets = await realmService.getLazerLocalBeatmapsets({
            includeOnly: localIncludeMode,
            preferIdForUpstreamUpdated: options.preferIdForUpstreamUpdated ?? true
          })
          for (const b of lazerLocalBeatmapsets) {
            if (b.isOutdatedOrModified && typeof b.onlineId === 'number') {
              demotedBeatmapsetIds.add(b.onlineId)
            }
          }
        }
      }

      // Remove duplicates, filter out demoted outdated/modified IDs, and sort
      const uniqueIds = Array.from(new Set(beatmapsetIds))
        .filter((id) => !demotedBeatmapsetIds.has(id))
        .sort((a, b) => a - b)
      if (is.dev) console.log('Total unique beatmapset IDs:', uniqueIds.length)

      // Get save path from user
      if (is.dev) console.log('Opening save dialog...')
      let filePath: string | undefined

      if (shouldWriteOnlineBackup) {
        const saveResult = await dialog.showSaveDialog({
          title: 'Save Beatmapset IDs',
          defaultPath: defaultPath || buildBackupFileName(),
          filters: [
            { name: 'Beatmap Backup Files', extensions: ['bbak'] },
            { name: 'All Files', extensions: ['*'] }
          ]
        })
        filePath = saveResult.filePath
      } else {
        // Local-only export: ask for output directory instead of a .bbak file
        const openResult = await dialog.showOpenDialog({
          title: 'Select Output Folder',
          properties: ['openDirectory', 'createDirectory']
        })
        filePath = openResult.filePaths[0]
      }

      if (!filePath) {
        if (is.dev) console.log('Save dialog cancelled')
        return {
          success: false,
          count: 0,
          outputPath: '',
          error: 'cancelled'
        }
      }

      if (shouldWriteOnlineBackup) {
        if (is.dev) console.log('Saving to file:', filePath)
        // Write to file atomically with header and comments
        await atomicWriteFile(filePath, buildBackupContent(uniqueIds, options))
        if (is.dev) console.log('File saved successfully')
      }

      const result: ExportResult = {
        success: true,
        count: uniqueIds.length,
        outputPath: filePath
      }

      // Stable and lazer local exports share the same output directory so all .osz
      // files land together, following the same backup-YYYYMMDD naming convention.
      const localOutputDirectory =
        shouldWriteLocalOsz && (options.stable || options.lazer)
          ? shouldWriteOnlineBackup
            ? path.join(path.dirname(filePath), getBackupBaseNameFromFilePath(filePath))
            : path.join(filePath, buildLocalOszDirectoryName())
          : ''

      let totalLocalCount = 0
      let exportedLocalCount = 0

      if (shouldWriteLocalOsz && (options.stable || options.lazer)) {
        if (options.stable) {
          totalLocalCount += stableScanBreakdown
            ? stableScanBreakdown.count
            : localBeatmapExport.scanStableLocalBeatmaps().count
        }
        if (options.lazer) {
          if (!shouldDemoteOutdatedBeatmaps(options)) {
            lazerLocalBeatmapsets = await realmService.getLazerLocalBeatmapsets()
          }
          totalLocalCount += lazerLocalBeatmapsets.length
        }
        if (totalLocalCount > 0) {
          onProgress?.({
            current: 0,
            total: totalLocalCount,
            percent: 0
          })
        }
      }

      if (shouldWriteLocalOsz && options.stable) {
        if (options.backupByCollection && !stableCollectionBeatmapMd5s) {
          stableCollectionBeatmapMd5s =
            await collectionService.resolveSelectedStableCollectionBeatmapMd5s({
              stable: options.stable,
              lazer: options.lazer,
              mergeMode: options.collectionMergeMode ?? 'merge',
              selectedKeys: options.selectedCollections ?? []
            })
        }
        const localResult = localBeatmapExport.exportStableLocalBeatmaps({
          stable: options.stable,
          outputDirectory: localOutputDirectory,
          beatmapMd5s: options.backupByCollection ? (stableCollectionBeatmapMd5s ?? []) : undefined,
          ...(shouldDemoteOutdatedBeatmaps(options)
            ? {
                mode: localIncludeMode,
                preferIdForUpstreamUpdated: options.preferIdForUpstreamUpdated ?? true
              }
            : {}),
          onProgress: (p) => {
            exportedLocalCount++
            const percent =
              totalLocalCount > 0 ? Math.round((exportedLocalCount / totalLocalCount) * 100) : 100
            onProgress?.({
              current: exportedLocalCount,
              total: totalLocalCount,
              percent,
              currentBeatmap: p.name
            })
          }
        })
        result.local = {
          count: localResult.count,
          ...(localResult.outdatedCount !== undefined && {
            outdatedCount: localResult.outdatedCount
          }),
          outputPath: localResult.outputPath,
          skipped: localResult.skipped
        }
      }

      if (shouldWriteLocalOsz && options.lazer) {
        const lazerPath = getOsuLazerPath()
        if (!lazerPath) throw new Error('Osu lazer path not set')

        const beatmapsets =
          lazerLocalBeatmapsets.length > 0
            ? lazerLocalBeatmapsets
            : await realmService.getLazerLocalBeatmapsets(
                shouldDemoteOutdatedBeatmaps(options)
                  ? {
                      includeOnly: localIncludeMode,
                      preferIdForUpstreamUpdated: options.preferIdForUpstreamUpdated ?? true
                    }
                  : undefined
              )
        const lazerResult = localBeatmapExport.exportLazerLocalBeatmaps(
          beatmapsets,
          lazerPath,
          localOutputDirectory,
          (p) => {
            exportedLocalCount++
            const percent =
              totalLocalCount > 0 ? Math.round((exportedLocalCount / totalLocalCount) * 100) : 100
            onProgress?.({
              current: exportedLocalCount,
              total: totalLocalCount,
              percent,
              currentBeatmap: p.name
            })
          }
        )
        result.localLazer = {
          count: lazerResult.count,
          ...(lazerResult.outdatedCount !== undefined && {
            outdatedCount: lazerResult.outdatedCount
          }),
          outputPath: lazerResult.outputPath,
          skipped: lazerResult.skipped
        }
      }

      if (shouldWriteLocalOsz && (options.stable || options.lazer) && !shouldWriteOnlineBackup) {
        result.outputPath = localOutputDirectory
      }

      if (options.backupByCollection) result.stats = collectionStats
      return result
    } catch (error: unknown) {
      console.error('Export failed in exportService:', error)
      if (error instanceof Error) {
        console.error('Error name:', error.name)
        console.error('Error message:', error.message)
        console.error('Error stack:', error.stack)
      }
      throw error
    }
  }
}
