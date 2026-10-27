import { DatabaseService } from './database/databaseService'
import type { OnlineBeatmapsetCacheRecord } from './database/types'

export interface OnlineDiffMetadata {
  beatmapId: number
  diffName: string
  md5: string
}

export interface OnlineBeatmapsetMetadata {
  beatmapsetId: number
  status: number // 1: Ranked, 2: Approved, 4: Loved, 0: Pending, -1: Graveyard, -99: NotFound
  lastUpdated: string
  diffs: OnlineDiffMetadata[]
}

export interface LocalBeatmapDiffInfo {
  beatmapId: number | null
  diffName: string
  md5: string
}

export type BeatmapExportCategory = 'keep_id' | 'export_osz'

export type BeatmapClassificationReason =
  | 'clean'
  | 'custom_diff'
  | 'ranked_modified'
  | 'upstream_updated'
  | 'unsubmitted'
  | 'not_found_online'

export interface BeatmapClassification {
  category: BeatmapExportCategory
  reason: BeatmapClassificationReason
}

const DEFAULT_FETCH_HEADERS = {
  'User-Agent':
    'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36',
  Accept: 'application/json'
}

const RANKED_CACHE_TTL_MS = 180 * 24 * 60 * 60 * 1000 // 180 days for immutable ranked maps
const UNRANKED_CACHE_TTL_MS = 3 * 24 * 60 * 60 * 1000 // 3 days for mutable pending/graveyard maps
const NOT_FOUND_CACHE_TTL_MS = 7 * 24 * 60 * 60 * 1000 // 7 days for 404 unsubmitted maps

/**
 * Classifies a local beatmapset against its online metadata to decide whether
 * to keep its Beatmapset ID in .bbak or export it as an offline .osz file.
 */
export function classifyBeatmapset(options: {
  localDiffs: LocalBeatmapDiffInfo[]
  onlineMeta: OnlineBeatmapsetMetadata | null
  preferIdForUpstreamUpdated?: boolean
}): BeatmapClassification {
  const { localDiffs, onlineMeta, preferIdForUpstreamUpdated = true } = options

  if (!onlineMeta || onlineMeta.status === -99) {
    return { category: 'export_osz', reason: 'unsubmitted' }
  }

  if (localDiffs.length === 0) {
    return { category: 'export_osz', reason: 'unsubmitted' }
  }

  const onlineDiffMap = new Map<number, OnlineDiffMetadata>()
  for (const d of onlineMeta.diffs) {
    onlineDiffMap.set(d.beatmapId, d)
  }

  // 1. Check for custom / user-created difficulties
  for (const local of localDiffs) {
    if (local.beatmapId === null || local.beatmapId <= 0) {
      return { category: 'export_osz', reason: 'custom_diff' }
    }

    if (!onlineDiffMap.has(local.beatmapId)) {
      return { category: 'export_osz', reason: 'custom_diff' }
    }

    // Check for tool-generated difficulty patterns (osu-trainer, speed rates, practice diffs)
    if (
      /\b(osu-trainer|\+\d+(\.\d+)?x|\d+(\.\d+)?x|practice|custom)\b/i.test(local.diffName) &&
      !onlineMeta.diffs.some(
        (od) => od.beatmapId === local.beatmapId && od.diffName === local.diffName
      )
    ) {
      return { category: 'export_osz', reason: 'custom_diff' }
    }
  }

  // 2. Check MD5 hashes of all local diffs against online official files
  let hasMd5Mismatch = false
  for (const local of localDiffs) {
    const online = onlineDiffMap.get(local.beatmapId!)
    if (!online) {
      return { category: 'export_osz', reason: 'custom_diff' }
    }
    if (online.md5.toLowerCase() !== local.md5.toLowerCase()) {
      hasMd5Mismatch = true
      break
    }
  }

  // Also check if online added new difficulties that local is missing
  const hasMissingDiffs = localDiffs.length < onlineMeta.diffs.length

  if (!hasMd5Mismatch && !hasMissingDiffs) {
    return { category: 'keep_id', reason: 'clean' }
  }

  // 3. If there is a mismatch:
  // For Ranked / Approved / Loved (status > 0): mapper cannot edit once ranked.
  // A local MD5 mismatch means the player edited notes/timing locally.
  if (onlineMeta.status > 0) {
    return { category: 'export_osz', reason: 'ranked_modified' }
  }

  // For Pending / WIP / Graveyard (status <= 0):
  // The mapper updated the map on Bancho upstream.
  if (preferIdForUpstreamUpdated) {
    return { category: 'keep_id', reason: 'upstream_updated' }
  }

  return { category: 'export_osz', reason: 'upstream_updated' }
}

export class OnlineBeatmapService {
  private static instance: OnlineBeatmapService

  static getInstance(): OnlineBeatmapService {
    if (!OnlineBeatmapService.instance) {
      OnlineBeatmapService.instance = new OnlineBeatmapService()
    }
    return OnlineBeatmapService.instance
  }

  /**
   * Retrieves online beatmapset metadata, reading from SQLite cache first.
   * If cache misses or expired, queries mirrors with automatic fallback.
   */
  async getBeatmapsetMetadata(beatmapsetId: number): Promise<OnlineBeatmapsetMetadata | null> {
    if (beatmapsetId <= 0) return null

    // 1. Try SQLite cache
    try {
      const db = DatabaseService.getInstance()
      const cached = db.getOnlineBeatmapsetCache(beatmapsetId)
      if (cached && cached.expiresAt > Date.now()) {
        return this.parseCachedRecord(cached)
      }
    } catch {
      // Database unavailable or error, proceed to network
    }

    // 2. Fetch from mirrors
    const meta = await this.fetchFromMirrors(beatmapsetId)

    // 3. Save to SQLite cache
    if (meta) {
      try {
        const db = DatabaseService.getInstance()
        const isRanked = meta.status > 0
        const ttl =
          meta.status === -99
            ? NOT_FOUND_CACHE_TTL_MS
            : isRanked
              ? RANKED_CACHE_TTL_MS
              : UNRANKED_CACHE_TTL_MS

        const diffHashes: Record<number, string> = {}
        const diffNames: Record<number, string> = {}
        for (const d of meta.diffs) {
          diffHashes[d.beatmapId] = d.md5
          diffNames[d.beatmapId] = d.diffName
        }

        db.upsertOnlineBeatmapsetCache({
          beatmapsetId: meta.beatmapsetId,
          status: meta.status,
          lastUpdated: meta.lastUpdated,
          diffHashesJson: JSON.stringify(diffHashes),
          diffNamesJson: JSON.stringify(diffNames),
          cachedAt: Date.now(),
          expiresAt: Date.now() + ttl
        })
      } catch {
        // Cache write failed, continue
      }
    }

    return meta && meta.status !== -99 ? meta : null
  }

  /**
   * Fetches metadata for multiple beatmapsets in batches, utilizing SQLite cache.
   */
  async getBeatmapsetMetadataBatch(
    beatmapsetIds: number[],
    onProgress?: (done: number, total: number) => void
  ): Promise<Map<number, OnlineBeatmapsetMetadata | null>> {
    const results = new Map<number, OnlineBeatmapsetMetadata | null>()
    const missingIds: number[] = []

    // 1. Check cache for all IDs
    try {
      const db = DatabaseService.getInstance()
      for (const id of beatmapsetIds) {
        if (id <= 0) {
          results.set(id, null)
          continue
        }
        const cached = db.getOnlineBeatmapsetCache(id)
        if (cached && cached.expiresAt > Date.now()) {
          const parsed = this.parseCachedRecord(cached)
          results.set(id, parsed.status === -99 ? null : parsed)
        } else {
          missingIds.push(id)
        }
      }
    } catch {
      missingIds.push(...beatmapsetIds.filter((id) => id > 0))
    }

    let completed = beatmapsetIds.length - missingIds.length
    if (onProgress) onProgress(completed, beatmapsetIds.length)

    if (missingIds.length === 0) {
      return results
    }

    // 2. Fetch missing items with concurrency limit of 5
    const CONCURRENCY = 5
    for (let i = 0; i < missingIds.length; i += CONCURRENCY) {
      const chunk = missingIds.slice(i, i + CONCURRENCY)
      const chunkResults = await Promise.all(chunk.map((id) => this.getBeatmapsetMetadata(id)))

      for (let j = 0; j < chunk.length; j++) {
        results.set(chunk[j], chunkResults[j])
      }

      completed += chunk.length
      if (onProgress) onProgress(completed, beatmapsetIds.length)

      // Slight breather to avoid hammering
      if (i + CONCURRENCY < missingIds.length) {
        await new Promise((resolve) => setTimeout(resolve, 50))
      }
    }

    return results
  }

  private parseCachedRecord(record: OnlineBeatmapsetCacheRecord): OnlineBeatmapsetMetadata {
    let diffHashes: Record<string, string> = {}
    let diffNames: Record<string, string> = {}
    try {
      diffHashes = JSON.parse(record.diffHashesJson)
      diffNames = JSON.parse(record.diffNamesJson)
    } catch {
      // Ignore parse failure
    }

    const diffs: OnlineDiffMetadata[] = []
    for (const [bmIdStr, md5] of Object.entries(diffHashes)) {
      const beatmapId = Number(bmIdStr)
      if (!Number.isNaN(beatmapId)) {
        diffs.push({
          beatmapId,
          diffName: diffNames[bmIdStr] || '',
          md5
        })
      }
    }

    return {
      beatmapsetId: record.beatmapsetId,
      status: record.status,
      lastUpdated: record.lastUpdated,
      diffs
    }
  }

  private async fetchFromMirrors(beatmapsetId: number): Promise<OnlineBeatmapsetMetadata | null> {
    // Mirror 1: Mino (catboy.best) - 1,200 req/min
    try {
      const res = await fetch(`https://catboy.best/api/s/${beatmapsetId}`, {
        headers: DEFAULT_FETCH_HEADERS,
        signal: AbortSignal.timeout(6000)
      })
      if (res.status === 404) {
        return { beatmapsetId, status: -99, lastUpdated: '', diffs: [] }
      }
      if (res.ok) {
        const data = (await res.json()) as {
          SetID: number
          RankedStatus: number
          LastUpdate: string
          ChildrenBeatmaps?: Array<{
            BeatmapID: number
            DiffName?: string
            FileMD5?: string
          }>
        }
        return this.parseCheesegullResponse(data)
      }
    } catch {
      // Mino failed, try next
    }

    // Mirror 2: osu.direct - 120 req/min
    try {
      const res = await fetch(`https://osu.direct/api/s/${beatmapsetId}`, {
        headers: DEFAULT_FETCH_HEADERS,
        signal: AbortSignal.timeout(6000)
      })
      if (res.status === 404) {
        return { beatmapsetId, status: -99, lastUpdated: '', diffs: [] }
      }
      if (res.ok) {
        const data = (await res.json()) as {
          SetID: number
          RankedStatus: number
          LastUpdate: string
          ChildrenBeatmaps?: Array<{
            BeatmapID: number
            DiffName?: string
            FileMD5?: string
          }>
        }
        return this.parseCheesegullResponse(data)
      }
    } catch {
      // osu.direct failed, try next
    }

    // Mirror 3: Nekoha (mirror.nekoha.moe)
    try {
      const res = await fetch(`https://mirror.nekoha.moe/api/beatmapset/${beatmapsetId}`, {
        headers: DEFAULT_FETCH_HEADERS,
        signal: AbortSignal.timeout(6000)
      })
      if (res.status === 404) {
        return { beatmapsetId, status: -99, lastUpdated: '', diffs: [] }
      }
      if (res.ok) {
        const data = (await res.json()) as {
          id: number
          ranked?: number
          status?: number | string
          last_updated?: string
          beatmaps?: Array<{
            id: number
            version?: string
            checksum?: string
          }>
        }
        return this.parseNekohaResponse(data)
      }
    } catch {
      // All mirrors failed
    }

    return null
  }

  private parseCheesegullResponse(data: {
    SetID: number
    RankedStatus: number
    LastUpdate: string
    ChildrenBeatmaps?: Array<{
      BeatmapID: number
      DiffName?: string
      FileMD5?: string
    }>
  }): OnlineBeatmapsetMetadata {
    const diffs: OnlineDiffMetadata[] = []
    if (Array.isArray(data.ChildrenBeatmaps)) {
      for (const child of data.ChildrenBeatmaps) {
        if (typeof child.BeatmapID === 'number' && child.FileMD5) {
          diffs.push({
            beatmapId: child.BeatmapID,
            diffName: child.DiffName || '',
            md5: child.FileMD5.toLowerCase()
          })
        }
      }
    }

    return {
      beatmapsetId: data.SetID,
      status: data.RankedStatus,
      lastUpdated: data.LastUpdate || '',
      diffs
    }
  }

  private parseNekohaResponse(data: {
    id: number
    ranked?: number
    status?: number | string
    last_updated?: string
    beatmaps?: Array<{
      id: number
      version?: string
      checksum?: string
    }>
  }): OnlineBeatmapsetMetadata {
    const diffs: OnlineDiffMetadata[] = []
    if (Array.isArray(data.beatmaps)) {
      for (const b of data.beatmaps) {
        if (typeof b.id === 'number' && b.checksum) {
          diffs.push({
            beatmapId: b.id,
            diffName: b.version || '',
            md5: b.checksum.toLowerCase()
          })
        }
      }
    }

    let status = 0
    if (typeof data.ranked === 'number') {
      status = data.ranked
    } else if (typeof data.status === 'number') {
      status = data.status
    }

    return {
      beatmapsetId: data.id,
      status,
      lastUpdated: data.last_updated || '',
      diffs
    }
  }
}

export const onlineBeatmapService = OnlineBeatmapService.getInstance()
