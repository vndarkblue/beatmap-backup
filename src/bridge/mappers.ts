import { commands } from '@/bindings/tauri'
import type {
  AppInfoDto,
  BeatmapFilterQuery_Deserialize,
  BeatmapSource,
  BeatmapStatus,
  GameMode,
  MirrorId,
  QueueItem_Serialize,
  SortField,
  SortOrder,
  StatRange_Deserialize
} from '@/bindings/tauri'
import type { StatRanges } from '@/components/filter/types'
import { DefaultBeatmapMirrors } from '@/config/beatmapMirrors'
import type { DownloadTask } from '@/preload/electronApiTypes'

export function mapMirrorNameToId(name: string): MirrorId | null {
  switch (name.trim().toLowerCase()) {
    case 'osu.direct':
    case 'osu-direct':
      return 'osu-direct'
    case 'nerinyan':
      return 'nerinyan'
    case 'catboy.best':
    case 'catboy':
      return 'catboy'
    case 'nekoha':
      return 'nekoha'
    case 'beatconnect':
      return 'beatconnect'
    case 'sayobot':
      return 'sayobot'
    default:
      return null
  }
}

export function mapMirrorIdToName(id?: MirrorId | null): string | undefined {
  if (!id) return undefined
  switch (id) {
    case 'osu-direct':
      return 'osu.direct'
    case 'nerinyan':
      return 'NeriNyan'
    case 'catboy':
      return 'catboy.best'
    case 'nekoha':
      return 'Nekoha'
    case 'beatconnect':
      return 'BeatConnect'
    case 'sayobot':
      return 'Sayobot'
  }
}

export function mapQueueItemToTask(q: QueueItem_Serialize): DownloadTask {
  const fallbackMirror = DefaultBeatmapMirrors[0]
  const currentMirrorName = mapMirrorIdToName(q.currentMirror)
  const lastUsedMirrorName = mapMirrorIdToName(q.lastUsedMirror) || currentMirrorName
  const mirrorObj =
    DefaultBeatmapMirrors.find((m) => m.name === (currentMirrorName || lastUsedMirrorName)) ||
    fallbackMirror
  const remainingTime =
    q.speedBytesPerSec > 0 && q.totalBytes > q.bytesDownloaded
      ? Math.round((q.totalBytes - q.bytesDownloaded) / q.speedBytesPerSec)
      : 0
  const beatmapTitle = q.title
    ? q.artist
      ? `${q.artist} - ${q.title}`
      : q.title
    : `BeatmapSet #${q.beatmapsetId}`

  return {
    id: String(q.beatmapsetId),
    beatmapsetId: String(q.beatmapsetId),
    mirror: mirrorObj,
    noVideo: false,
    status:
      q.status === 'queued' || q.status === 'paused'
        ? 'waiting'
        : q.status === 'downloading'
          ? 'downloading'
          : q.status === 'completed'
            ? 'completed'
            : 'error',
    progress: q.progress ?? 0,
    speed: q.speedBytesPerSec,
    remainingTime,
    error: q.errorMessage || undefined,
    assignedMirror: currentMirrorName,
    lastUsedMirror: lastUsedMirrorName,
    fileName: q.fileName || undefined,
    filePath: q.filePath || undefined,
    beatmapTitle
  }
}

export function joinPath(...parts: string[]): string {
  return parts
    .map((p, i) => (i === 0 ? p.replace(/[\\/]+$/, '') : p.replace(/^[\\/]+|[\\/]+$/g, '')))
    .filter(Boolean)
    .join('/')
}

export function getBackupTimestamp(): string {
  const now = new Date()
  const year = now.getFullYear()
  const month = String(now.getMonth() + 1).padStart(2, '0')
  const day = String(now.getDate()).padStart(2, '0')
  const hours = String(now.getHours()).padStart(2, '0')
  const minutes = String(now.getMinutes()).padStart(2, '0')
  const seconds = String(now.getSeconds()).padStart(2, '0')
  return `${year}-${month}-${day}_${hours}-${minutes}-${seconds}`
}

export async function unwrap<T>(
  promise: Promise<{ status: 'ok'; data: T } | { status: 'error'; error: { message: string } }>
): Promise<T> {
  const res = await promise
  if (res.status === 'error') {
    throw new Error(res.error?.message || 'Operation failed')
  }
  return res.data
}

let cachedAppInfo: AppInfoDto | null = null
export async function getCachedAppInfo(): Promise<AppInfoDto> {
  if (!cachedAppInfo) {
    cachedAppInfo = await unwrap(commands.getAppInfo())
  }
  return cachedAppInfo
}

export function subscribeTauriEvent<TPayload>(
  eventObj: { listen: (cb: (e: { payload: TPayload }) => void) => Promise<() => void> },
  onPayload: (payload: TPayload) => void
): () => void {
  let active = true
  let unlisten: (() => void) | null = null
  eventObj
    .listen((e) => {
      if (!active) return
      onPayload(e.payload)
    })
    .then((fn) => {
      if (!active) fn()
      else unlisten = fn
    })

  return () => {
    active = false
    unlisten?.()
  }
}

function toStatRange(
  pair: [number, number] | undefined,
  defaultMin: number,
  defaultMax: number
): StatRange_Deserialize | null {
  if (!pair || (pair[0] <= defaultMin && pair[1] >= defaultMax)) {
    return null
  }
  return {
    min: pair[0] > defaultMin ? pair[0] : null,
    max: pair[1] < defaultMax ? pair[1] : null
  }
}

const SORT_FIELD_MAP: Record<string, SortField> = {
  title: 'title',
  artist: 'artist',
  bpm: 'bpm',
  stars: 'stars',
  difficulty: 'stars',
  length: 'drainTime',
  drainTime: 'drainTime',
  relevance: 'relevance',
  creator: 'creator',
  version: 'version'
}

export function buildBeatmapFilterQuery(
  filter: Record<string, unknown>,
  limit?: number,
  offset?: number
): BeatmapFilterQuery_Deserialize {
  const generalSearch = (filter.generalSearch as string) || ''
  const modes = (filter.modes as GameMode[]) || null

  let statuses: BeatmapStatus[] | null = null
  if (typeof filter.status === 'string') {
    const rawStatus = filter.status.trim()
    if (rawStatus === 'hasLeaderboard') {
      statuses = ['ranked', 'approved', 'qualified', 'loved']
    } else if (rawStatus === 'unranked') {
      statuses = ['pending', 'graveyard', 'unranked']
    } else if (rawStatus === 'any' || !rawStatus) {
      statuses = null
    } else {
      statuses = [rawStatus as BeatmapStatus]
    }
  } else if (Array.isArray(filter.status) && filter.status.length > 0) {
    statuses = filter.status as BeatmapStatus[]
  }

  let dataSources: BeatmapSource[] | null = null
  if (Array.isArray(filter.dataSources)) {
    dataSources = filter.dataSources as BeatmapSource[]
  } else if (typeof filter.stable === 'boolean' || typeof filter.lazer === 'boolean') {
    const list: BeatmapSource[] = []
    if (filter.stable) {
      list.push('osu_db', 'local_scan')
    }
    if (filter.lazer) {
      list.push('lazer_db')
    }
    dataSources = list
  }

  const rawSortBy = filter.sortBy as string
  const sortBy: SortField | null = SORT_FIELD_MAP[rawSortBy] ?? null
  const sortOrder: SortOrder = filter.sortOrder === 'desc' ? 'desc' : 'asc'

  const length = Array.isArray(filter.lengthRange) && filter.lengthRange.length === 2
    ? toStatRange(filter.lengthRange as [number, number], 0, 1800)
    : null

  let stars: StatRange_Deserialize | null = null
  let ar: StatRange_Deserialize | null = null
  let cs: StatRange_Deserialize | null = null
  let hp: StatRange_Deserialize | null = null
  let od: StatRange_Deserialize | null = null
  let bpm: StatRange_Deserialize | null = null

  const modeStats = filter.modeStats as Record<string, StatRanges> | undefined
  if (modeStats) {
    const primaryMode = modes && modes.length > 0 ? modes[0] : 'osu'
    const stats = modeStats[primaryMode]
    if (stats) {
      stars = toStatRange(stats.stars, 0, 12)
      bpm = toStatRange(stats.bpm, 0, 400)
      cs = toStatRange(stats.cs, primaryMode === 'mania' ? 1 : 0, 10)
      ar = toStatRange(stats.ar, 0, 10)
      hp = toStatRange(stats.hp, 0, 10)
      od = toStatRange(stats.od, 0, 10)
    }
  }

  const page = (filter.page as number) || 1
  const pageSize = (filter.pageSize as number) || 25

  return {
    search: generalSearch.trim() ? generalSearch.trim() : null,
    modes: modes && modes.length > 0 ? modes : null,
    statuses,
    dataSources,
    stars,
    ar,
    cs,
    hp,
    od,
    bpm,
    length,
    sortBy,
    sortOrder,
    limit: limit !== undefined ? limit : pageSize,
    offset: offset !== undefined ? offset : (page - 1) * pageSize
  }
}
