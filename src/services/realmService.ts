import type Realm from 'realm'

let realmConstructor: typeof Realm | null = null

async function getRealm(): Promise<typeof Realm> {
  if (!realmConstructor) {
    const mod = await import('realm')
    realmConstructor = (mod.default || mod) as unknown as typeof Realm
  }
  return realmConstructor
}

function getRealmSync(): typeof Realm {
  if (!realmConstructor) {
    // eslint-disable-next-line @typescript-eslint/no-require-imports
    const mod = require('realm')
    realmConstructor = (mod.default || mod) as unknown as typeof Realm
  }
  return realmConstructor!
}
import {
  getOsuLazerPath,
  getOsuLazerResolvedDataPath,
  setOsuLazerResolvedDataPath
} from './settingsStore'
import { probeLazerPath } from './pathAutoDetect'
import { is } from '../utils/env'
import path from 'path'
import fs from 'fs'
import {
  classifyBeatmapset,
  type OnlineBeatmapsetMetadata,
  type LocalBeatmapDiffInfo
} from './onlineBeatmapService'

interface DynamicRealmSchema {
  name: string
  properties?: Record<string, unknown>
}

interface BeatmapsetIdScanSummary {
  processed: number
  accepted: number
  skippedInvalidOnlineId: number
}

interface BeatmapDatabaseScanSummary {
  processed: number
  accepted: number
  skippedMissingMd5: number
}

function isErrorWithMessage(error: unknown): error is { message: string } {
  return (
    typeof error === 'object' &&
    error !== null &&
    'message' in error &&
    typeof (error as { message?: unknown }).message === 'string'
  )
}

function getResolvedRealmPath(): string {
  const osuLazerPath = getOsuLazerPath()
  if (!osuLazerPath) {
    throw new Error('Osu lazer path not set')
  }

  // Check if we have a cached resolved data path that is still valid
  const cachedResolvedPath = getOsuLazerResolvedDataPath()
  const candidateDataDir = cachedResolvedPath || osuLazerPath

  let probe = probeLazerPath(candidateDataDir)
  let effectiveDataDir = probe.valid && probe.resolvedDataPath ? probe.resolvedDataPath : null

  if (!effectiveDataDir && candidateDataDir !== osuLazerPath) {
    probe = probeLazerPath(osuLazerPath)
    if (probe.valid && probe.resolvedDataPath) {
      effectiveDataDir = probe.resolvedDataPath
      setOsuLazerResolvedDataPath(effectiveDataDir)
    }
  } else if (effectiveDataDir && effectiveDataDir !== cachedResolvedPath) {
    setOsuLazerResolvedDataPath(effectiveDataDir)
  }

  const searchDir = effectiveDataDir || osuLazerPath

  let realmPath = path.join(searchDir, 'client.realm')
  if (!fs.existsSync(realmPath)) {
    realmPath = path.join(searchDir, 'files', 'client.realm')
    if (!fs.existsSync(realmPath)) {
      throw new Error(
        `client.realm file not found in '${searchDir}' or in its 'files' subdirectory. Please ensure the path is correct or the file exists.`
      )
    }
  }
  return realmPath
}

function readProperty(object: unknown, keys: string[]): unknown {
  if (object == null) return undefined
  for (const key of keys) {
    if (typeof object === 'object' && key in (object as Record<string, unknown>)) {
      return (object as Record<string, unknown>)[key]
    }
    if (
      typeof object === 'object' &&
      object !== null &&
      Object.prototype.hasOwnProperty.call(object, key)
    ) {
      return (object as Record<string, unknown>)[key]
    }
  }
  return undefined
}

function readNestedProperty(object: unknown, pathKeys: string[]): unknown {
  let current: unknown = object
  for (const key of pathKeys) {
    if (
      typeof current === 'object' &&
      current !== null &&
      key in (current as Record<string, unknown>)
    ) {
      current = (current as Record<string, unknown>)[key]
      continue
    }
    if (
      typeof current === 'object' &&
      current !== null &&
      Object.prototype.hasOwnProperty.call(current, key)
    ) {
      current = (current as Record<string, unknown>)[key]
    } else {
      return undefined
    }
  }
  return current
}

function pickObjectTypeName(schema: DynamicRealmSchema[], preferred: string): string | undefined {
  const exact = schema.find((s) => s.name === preferred)?.name
  if (exact) return exact
  return schema.find((s) => s.name.toLowerCase().includes(preferred.toLowerCase()))?.name
}

function toUnknownArray(value: unknown): unknown[] {
  if (Array.isArray(value)) return value
  if (value && typeof value === 'object' && Symbol.iterator in value) {
    try {
      return Array.from(value as Iterable<unknown>)
    } catch {
      return []
    }
  }
  return []
}

function mapRulesetToModeInt(ruleset: unknown): number {
  if (typeof ruleset === 'number') return ruleset
  if (typeof ruleset === 'string') {
    if (ruleset === 'taiko') return 1
    if (ruleset === 'fruits' || ruleset === 'catch') return 2
    if (ruleset === 'mania') return 3
    return 0
  }
  if (typeof ruleset === 'object' && ruleset !== null) {
    const onlineId = readProperty(ruleset, ['OnlineID', 'onlineID'])
    if (typeof onlineId === 'number') return onlineId
    const shortName = readProperty(ruleset, ['ShortName', 'shortName'])
    if (typeof shortName === 'string') {
      if (shortName === 'taiko') return 1
      if (shortName === 'fruits' || shortName === 'catch') return 2
      if (shortName === 'mania') return 3
      return 0
    }
  }
  return 0
}

function normalizeRankStatus(value: unknown): string {
  const num = typeof value === 'number' ? value : Number(value)
  if (!Number.isFinite(num)) return 'unranked'
  switch (num) {
    case 4:
      return 'loved'
    case 3:
      return 'qualified'
    case 2:
      return 'approved'
    case 1:
      return 'ranked'
    case 0:
      return 'pending'
    case -1:
      return 'wip'
    case -2:
      return 'graveyard'
    default:
      return 'unranked'
  }
}

export interface LazerLocalBeatmapset {
  id: string
  onlineId?: number
  isOutdatedOrModified?: boolean
  title: string
  artist: string
  files: Array<{ filename: string; hash: string }>
}

export type LazerLocalIncludeMode = 'local' | 'outdated' | 'both'

export function isLazerBeatmapsetOutdatedOrModified(
  beatmapset: unknown,
  onlineMetaBySetId?: ReadonlyMap<number, OnlineBeatmapsetMetadata | null> | null,
  preferIdForUpstreamUpdated = true
): boolean {
  const beatmapsRaw = readProperty(beatmapset, ['Beatmaps', 'beatmaps'])
  const beatmapsArr = toUnknownArray(beatmapsRaw)
  if (beatmapsArr.length === 0) return false

  const onlineIdRaw = readProperty(beatmapset, ['OnlineID', 'onlineID'])
  const onlineId = typeof onlineIdRaw === 'number' && onlineIdRaw > 0 ? onlineIdRaw : null

  if (onlineMetaBySetId && onlineId !== null && onlineMetaBySetId.has(onlineId)) {
    const onlineMeta = onlineMetaBySetId.get(onlineId) ?? null
    const localDiffs: LocalBeatmapDiffInfo[] = beatmapsArr.map((bm) => {
      const bmOnlineId = readProperty(bm, ['OnlineID', 'onlineID'])
      const md5Raw = readProperty(bm, ['MD5Hash', 'md5Hash', 'Hash', 'md5'])
      const diffNameRaw = readProperty(bm, [
        'DifficultyName',
        'difficultyName',
        'Version',
        'version'
      ])
      return {
        beatmapId: typeof bmOnlineId === 'number' ? bmOnlineId : null,
        diffName: typeof diffNameRaw === 'string' ? diffNameRaw : '',
        md5: typeof md5Raw === 'string' ? md5Raw : ''
      }
    })
    const classification = classifyBeatmapset({
      localDiffs,
      onlineMeta,
      preferIdForUpstreamUpdated
    })
    return classification.category === 'export_osz'
  }

  for (const beatmap of beatmapsArr) {
    const statusRaw = readProperty(beatmap, ['Status', 'status', 'StatusInt', 'statusInt'])
    const statusNum = typeof statusRaw === 'number' ? statusRaw : Number(statusRaw)
    // In osu!lazer BeatmapOnlineStatus, -3 is LocallyModified
    if (Number.isFinite(statusNum) && statusNum === -3) {
      return true
    }

    const md5Raw = readProperty(beatmap, ['MD5Hash', 'md5Hash', 'Hash', 'md5'])
    const onlineMd5Raw = readProperty(beatmap, ['OnlineMD5Hash', 'onlineMD5Hash', 'OnlineHash'])
    if (
      typeof md5Raw === 'string' &&
      md5Raw.trim() !== '' &&
      typeof onlineMd5Raw === 'string' &&
      onlineMd5Raw.trim() !== '' &&
      md5Raw.trim().toLowerCase() !== onlineMd5Raw.trim().toLowerCase()
    ) {
      return true
    }

    const bmOnlineId = readProperty(beatmap, ['OnlineID', 'onlineID'])
    if (typeof bmOnlineId === 'number' && bmOnlineId <= 0) {
      return true
    }
  }

  return false
}

export const realmService = {
  _lastBeatmapsetIdScanSummary: {
    processed: 0,
    accepted: 0,
    skippedInvalidOnlineId: 0
  } as BeatmapsetIdScanSummary,
  _lastBeatmapDatabaseScanSummary: {
    processed: 0,
    accepted: 0,
    skippedMissingMd5: 0
  } as BeatmapDatabaseScanSummary,

  getLastBeatmapsetIdScanSummary(): BeatmapsetIdScanSummary {
    return { ...this._lastBeatmapsetIdScanSummary }
  },

  getLastBeatmapDatabaseScanSummary(): BeatmapDatabaseScanSummary {
    return { ...this._lastBeatmapDatabaseScanSummary }
  },

  getRealmPath(): string | null {
    const osuLazerPath = getOsuLazerPath()
    if (!osuLazerPath) return null
    try {
      const realmPath = getResolvedRealmPath()
      return fs.existsSync(realmPath) ? realmPath : null
    } catch {
      return null
    }
  },

  getRealmSchemaVersion(): number {
    const realmPath = getResolvedRealmPath()

    try {
      const version = getRealmSync().schemaVersion(realmPath)
      return version
    } catch (error) {
      console.error('Failed to read Realm schema version:', error)
      throw new Error('Unable to read schema version from osu!lazer Realm database.')
    }
  },

  async getBeatmapsetIds(options?: {
    excludeOutdatedOrModified?: boolean
    onlineMetaBySetId?: ReadonlyMap<number, OnlineBeatmapsetMetadata | null>
    preferIdForUpstreamUpdated?: boolean
  }): Promise<number[]> {
    const realmPath = getResolvedRealmPath()
    let realm: Realm | null = null

    try {
      const Realm = await getRealm()
      const onDiskSchemaVersion = Realm.schemaVersion(realmPath)
      if (is.dev) console.log('osu!lazer realm schema version:', onDiskSchemaVersion)

      const realmConfig: Realm.Configuration = {
        path: realmPath,
        readOnly: true
      }
      if (is.dev) console.log('REALM CONFIG BEFORE OPEN:', JSON.stringify(realmConfig))

      realm = await Realm.open(realmConfig)

      const realmSchema = realm.schema as DynamicRealmSchema[]
      let targetTypeName: string | undefined = pickObjectTypeName(realmSchema, 'BeatmapSet')
      if (!targetTypeName) {
        const hasOnlineId = realmSchema.find(
          (s) => s.properties && Object.prototype.hasOwnProperty.call(s.properties, 'OnlineID')
        )
        if (hasOnlineId) {
          targetTypeName = hasOnlineId.name
          if (is.dev) {
            console.log(
              `Selected realm object type '${targetTypeName}' by presence of OnlineID property`
            )
          }
        }
      }
      if (!targetTypeName) {
        throw new Error(
          'Could not find a suitable object type containing OnlineID in osu!lazer Realm database. The file structure may have changed.'
        )
      }

      const beatmapsets = realm.objects(targetTypeName)
      const beatmapsetIds = new Set<number>()
      const scanSummary: BeatmapsetIdScanSummary = {
        processed: 0,
        accepted: 0,
        skippedInvalidOnlineId: 0
      }

      let index = 0
      for (const beatmapset of beatmapsets) {
        index++
        scanSummary.processed += 1
        const onlineId = readProperty(beatmapset, ['OnlineID', 'onlineID'])
        if (typeof onlineId === 'number' && Number.isInteger(onlineId) && onlineId > 0) {
          if (
            options?.excludeOutdatedOrModified &&
            isLazerBeatmapsetOutdatedOrModified(
              beatmapset,
              options?.onlineMetaBySetId,
              options?.preferIdForUpstreamUpdated
            )
          ) {
            scanSummary.skippedInvalidOnlineId += 1
          } else {
            scanSummary.accepted += 1
            beatmapsetIds.add(onlineId)
          }
        } else {
          scanSummary.skippedInvalidOnlineId += 1
        }
        if (index % 1000 === 0) {
          await new Promise<void>((resolve) => setImmediate(resolve))
        }
      }
      this._lastBeatmapsetIdScanSummary = scanSummary

      const sortedIds = Array.from(beatmapsetIds).sort((a, b) => a - b)
      return sortedIds
    } catch (error: unknown) {
      console.error(
        'Realm Open Error Details:',
        JSON.stringify(error, Object.getOwnPropertyNames(error))
      )
      let friendlyMessage = 'Failed to process Lazer Realm database.'
      if (isErrorWithMessage(error)) {
        const message = error.message
        if (message.includes('schema version') || message.includes('Schema version')) {
          friendlyMessage +=
            ' There might be a schema version mismatch. The app may need an update, or the Realm file structure has changed.'
        } else if (message.includes("Property 'OnlineID' must be of type 'int', got 'null'")) {
          friendlyMessage +=
            " Schema mismatch for OnlineID: Expected integer but received null. Consider changing schema to 'int?'."
        } else if (message.includes('Invalid mnemonic') || message.includes('schema mismatch')) {
          friendlyMessage +=
            ' The Realm file might be corrupted, an incorrect schema was provided, or the file structure is unexpected.'
        } else if (message.includes('No such file or directory')) {
          friendlyMessage += ` The Realm file was not found at the expected path: ${realmPath}.`
        }
      }
      throw new Error(friendlyMessage)
    } finally {
      if (realm && !realm.isClosed) {
        realm.close()
      }
    }
  },

  async getBeatmapsForDatabase(onProgress?: (processed: number, total: number) => void): Promise<
    Array<{
      md5: string
      beatmapId: number | null
      beatmapsetId: number | null
      modeInt: number
      ar: number
      cs: number
      hp: number
      od: number
      bpm: number
      totalLength: number
      hitLength: number
      version: string
      stars: number
      status: string
      artist: string
      artistUnicode: string
      title: string
      titleUnicode: string
      creator: string
      source: string
      tags: string
      rankedDate: string | null
      submittedDate: string | null
      video: boolean
      storyboard: boolean
    }>
  > {
    const realmPath = getResolvedRealmPath()
    const Realm = await getRealm()
    const realm = await Realm.open({
      path: realmPath,
      readOnly: true
    })

    try {
      const realmSchema = realm.schema as DynamicRealmSchema[]
      const beatmapType = pickObjectTypeName(realmSchema, 'Beatmap')
      if (!beatmapType) {
        throw new Error('Could not locate Beatmap object type in osu!lazer Realm schema.')
      }

      const rows: Array<{
        md5: string
        beatmapId: number | null
        beatmapsetId: number | null
        modeInt: number
        ar: number
        cs: number
        hp: number
        od: number
        bpm: number
        totalLength: number
        hitLength: number
        version: string
        stars: number
        status: string
        artist: string
        artistUnicode: string
        title: string
        titleUnicode: string
        creator: string
        source: string
        tags: string
        rankedDate: string | null
        submittedDate: string | null
        video: boolean
        storyboard: boolean
      }> = []
      const scanSummary: BeatmapDatabaseScanSummary = {
        processed: 0,
        accepted: 0,
        skippedMissingMd5: 0
      }

      const beatmaps = realm.objects(beatmapType)
      const totalCount = beatmaps.length
      for (let i = 0; i < totalCount; i++) {
        const beatmap = beatmaps[i]
        scanSummary.processed += 1
        const md5Raw = readProperty(beatmap, ['MD5Hash', 'Hash', 'md5', 'Checksum'])
        if (typeof md5Raw !== 'string' || md5Raw.length === 0) {
          scanSummary.skippedMissingMd5 += 1
          continue
        }

        const onlineId = readProperty(beatmap, ['OnlineID', 'ID', 'id'])
        const beatmapsetObject = readProperty(beatmap, ['BeatmapSet', 'beatmapSet'])
        const beatmapsetOnlineId =
          readNestedProperty(beatmapsetObject, ['OnlineID']) ??
          readNestedProperty(beatmapsetObject, ['ID']) ??
          readNestedProperty(beatmapsetObject, ['id'])
        const ruleset = readProperty(beatmap, ['Ruleset', 'Mode', 'mode'])
        const modeInt = mapRulesetToModeInt(ruleset)
        const difficultyObject = readProperty(beatmap, ['Difficulty', 'difficulty'])
        const metadataObject =
          readProperty(beatmap, ['Metadata', 'metadata']) ??
          readProperty(beatmapsetObject, ['Metadata', 'metadata'])
        const authorObject = readProperty(metadataObject, ['Author', 'author'])
        const beatmapStatus = readProperty(beatmap, ['Status', 'RankStatus'])
        const setStatus = readProperty(beatmapsetObject, ['Status', 'RankStatus'])

        rows.push({
          md5: md5Raw,
          beatmapId: typeof onlineId === 'number' && onlineId > 0 ? onlineId : null,
          beatmapsetId:
            typeof beatmapsetOnlineId === 'number' && beatmapsetOnlineId > 0
              ? beatmapsetOnlineId
              : null,
          modeInt,
          ar: Number(readProperty(difficultyObject, ['ApproachRate', 'AR']) ?? 0),
          cs: Number(readProperty(difficultyObject, ['CircleSize', 'CS']) ?? 0),
          hp: Number(readProperty(difficultyObject, ['DrainRate', 'HP']) ?? 0),
          od: Number(readProperty(difficultyObject, ['OverallDifficulty', 'OD']) ?? 0),
          bpm: Number(readProperty(beatmap, ['BPM', 'Bpm']) ?? 0),
          totalLength: Math.max(
            0,
            Math.floor(Number(readProperty(beatmap, ['Length', 'TotalLength']) ?? 0) / 1000)
          ),
          hitLength: Math.max(
            0,
            Math.floor(Number(readProperty(beatmap, ['Length', 'TotalLength']) ?? 0) / 1000)
          ),
          version: String(readProperty(beatmap, ['Version', 'DifficultyName']) ?? ''),
          stars:
            Math.round(Number(readProperty(beatmap, ['StarRating', 'starRating']) ?? 0) * 100) /
            100,
          status: normalizeRankStatus(beatmapStatus ?? setStatus ?? 'unranked'),
          artist: String(readProperty(metadataObject, ['Artist', 'artist']) ?? ''),
          artistUnicode: String(
            readProperty(metadataObject, ['ArtistUnicode', 'artistUnicode']) ?? ''
          ),
          title: String(readProperty(metadataObject, ['Title', 'title']) ?? ''),
          titleUnicode: String(
            readProperty(metadataObject, ['TitleUnicode', 'titleUnicode']) ?? ''
          ),
          creator: String(readProperty(authorObject, ['Username', 'username']) ?? ''),
          source: String(readProperty(metadataObject, ['Source', 'source']) ?? ''),
          tags: String(readProperty(metadataObject, ['Tags', 'tags']) ?? ''),
          rankedDate: (() => {
            const value = readProperty(beatmapsetObject, ['DateRanked', 'dateRanked'])
            return value instanceof Date ? value.toISOString() : value ? String(value) : null
          })(),
          submittedDate: (() => {
            const value = readProperty(beatmapsetObject, ['DateSubmitted', 'dateSubmitted'])
            return value instanceof Date ? value.toISOString() : value ? String(value) : null
          })(),
          video: Boolean(readProperty(beatmapsetObject, ['Video', 'video']) ?? false),
          storyboard: Boolean(readProperty(beatmapsetObject, ['Storyboard', 'storyboard']) ?? false)
        })
        scanSummary.accepted += 1

        if (onProgress && i % 2500 === 0) {
          onProgress(i, totalCount)
        }

        if (i > 0 && i % 500 === 0) {
          await new Promise<void>((resolve) => setImmediate(resolve))
        }
      }
      this._lastBeatmapDatabaseScanSummary = scanSummary

      return rows
    } finally {
      if (!realm.isClosed) {
        realm.close()
      }
    }
  },

  async getLazerLocalBeatmapsets(options?: {
    includeOnly?: LazerLocalIncludeMode
    onlineMetaBySetId?: ReadonlyMap<number, OnlineBeatmapsetMetadata | null>
    preferIdForUpstreamUpdated?: boolean
  }): Promise<LazerLocalBeatmapset[]> {
    const includeMode: LazerLocalIncludeMode = options?.includeOnly ?? 'local'
    const realmPath = getResolvedRealmPath()
    let realm: Realm | null = null

    try {
      const Realm = await getRealm()
      const realmConfig: Realm.Configuration = {
        path: realmPath,
        readOnly: true
      }
      realm = await Realm.open(realmConfig)

      const realmSchema = realm.schema as DynamicRealmSchema[]
      const targetTypeName = pickObjectTypeName(realmSchema, 'BeatmapSet')
      if (!targetTypeName) {
        throw new Error(
          'Could not find BeatmapSet type in osu!lazer Realm database. The file structure may have changed.'
        )
      }

      const beatmapsets = realm.objects(targetTypeName)
      const results: LazerLocalBeatmapset[] = []

      let index = 0
      for (const beatmapset of beatmapsets) {
        index++
        const onlineId = readProperty(beatmapset, ['OnlineID', 'onlineID'])
        const isPureLocal = typeof onlineId === 'number' && onlineId === -1
        const isOutdatedOnline =
          (includeMode === 'outdated' || includeMode === 'both') &&
          typeof onlineId === 'number' &&
          Number.isInteger(onlineId) &&
          onlineId > 0 &&
          isLazerBeatmapsetOutdatedOrModified(
            beatmapset,
            options?.onlineMetaBySetId,
            options?.preferIdForUpstreamUpdated
          )

        if (includeMode === 'local' && !isPureLocal) continue
        if (includeMode === 'outdated' && !isOutdatedOnline) continue
        if (includeMode === 'both' && !isPureLocal && !isOutdatedOnline) continue

        if (index % 500 === 0) {
          await new Promise<void>((resolve) => setImmediate(resolve))
        }

        const idRaw = readProperty(beatmapset, ['ID', 'id'])
        let id = 'unknown'
        if (typeof idRaw === 'string' && idRaw) {
          id = idRaw
        } else if (idRaw != null && typeof idRaw === 'object') {
          // Realm stores UUID as a BSON UUID object; toString() yields the UUID string,
          // possibly wrapped as "UUID(xxxxxxxx-xxxx-...)"
          const str = String(idRaw)
          if (str && str !== '[object Object]') {
            id = str.replace(/^UUID\(|\)$/g, '') || 'unknown'
          }
        }

        let title = 'Unknown'
        let artist = 'Unknown'
        const beatmapsRaw = readProperty(beatmapset, ['Beatmaps', 'beatmaps'])
        const beatmapsArr = toUnknownArray(beatmapsRaw)
        if (beatmapsArr.length > 0) {
          const firstBeatmap = beatmapsArr[0]
          const metadataRaw = readProperty(firstBeatmap, ['Metadata', 'metadata'])
          if (metadataRaw != null) {
            const titleRaw = readProperty(metadataRaw, ['Title', 'title'])
            const artistRaw = readProperty(metadataRaw, ['Artist', 'artist'])
            if (typeof titleRaw === 'string' && titleRaw.trim()) title = titleRaw.trim()
            if (typeof artistRaw === 'string' && artistRaw.trim()) artist = artistRaw.trim()
          }
        }

        const filesRaw = readProperty(beatmapset, ['Files', 'files'])
        const filesArr = toUnknownArray(filesRaw)
        const files: LazerLocalBeatmapset['files'] = []

        for (const fileEntry of filesArr) {
          const filename = readProperty(fileEntry, ['Filename', 'filename'])
          const fileObj = readProperty(fileEntry, ['File', 'file'])
          if (fileObj == null) continue
          const hash = readProperty(fileObj, ['Hash', 'hash'])
          if (typeof filename === 'string' && filename && typeof hash === 'string' && hash) {
            files.push({ filename, hash })
          }
        }

        if (files.length > 0) {
          results.push({
            id,
            ...(typeof onlineId === 'number' && onlineId > 0 ? { onlineId } : {}),
            ...(isOutdatedOnline ? { isOutdatedOrModified: true } : {}),
            title,
            artist,
            files
          })
        }
      }

      return results
    } catch (error: unknown) {
      let friendlyMessage = 'Failed to read local beatmapsets from osu!lazer Realm database.'
      if (isErrorWithMessage(error)) {
        const message = error.message
        if (message.includes('schema version') || message.includes('Schema version')) {
          friendlyMessage +=
            ' There might be a schema version mismatch. The app may need an update.'
        } else if (message.includes('No such file or directory')) {
          friendlyMessage += ' The Realm file was not found.'
        } else {
          friendlyMessage += ` ${message}`
        }
      }
      throw new Error(friendlyMessage)
    } finally {
      if (realm && !realm.isClosed) {
        realm.close()
      }
    }
  },

  async getCollections(): Promise<Array<{ name: string; beatmapMd5s: string[] }>> {
    const realmPath = getResolvedRealmPath()
    const Realm = await getRealm()
    const realm = await Realm.open({
      path: realmPath,
      readOnly: true
    })

    try {
      const realmSchema = realm.schema as DynamicRealmSchema[]
      // Prefer explicit osu!lazer type name, then fall back to generic "Collection".
      const collectionType =
        pickObjectTypeName(realmSchema, 'BeatmapCollection') ??
        pickObjectTypeName(realmSchema, 'Collection')
      if (!collectionType) {
        return []
      }

      const rows: Array<{ name: string; beatmapMd5s: string[] }> = []
      const collections = realm.objects(collectionType)
      for (const collection of collections) {
        const name = String(readProperty(collection, ['Name', 'name']) ?? '').trim()
        if (!name) continue

        const hashCandidates = [
          readProperty(collection, ['BeatmapMD5Hashes', 'beatmapMD5Hashes']),
          readProperty(collection, ['MD5Hashes', 'md5Hashes']),
          readProperty(collection, ['BeatmapHashes', 'beatmapHashes']),
          readProperty(collection, ['Hashes', 'hashes'])
        ]
        const beatmapsObject = readProperty(collection, ['Beatmaps', 'beatmaps'])
        const md5Set = new Set<string>()

        for (const candidate of hashCandidates) {
          for (const value of toUnknownArray(candidate)) {
            if (typeof value === 'string' && value.trim().length > 0) {
              md5Set.add(value.trim().toLowerCase())
            }
          }
        }

        for (const beatmap of toUnknownArray(beatmapsObject)) {
          const md5Value = readProperty(beatmap, ['MD5Hash', 'Hash', 'md5'])
          if (typeof md5Value === 'string' && md5Value.trim().length > 0) {
            md5Set.add(md5Value.trim().toLowerCase())
          }
        }

        rows.push({
          name,
          beatmapMd5s: Array.from(md5Set)
        })
      }

      return rows
    } finally {
      if (!realm.isClosed) {
        realm.close()
      }
    }
  }
}
