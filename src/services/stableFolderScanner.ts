import fs from 'fs'
import path from 'path'

export interface OsuFileMetadataIds {
  beatmapId: number | null
  beatmapsetId: number | null
  version?: string
}

export function parseOsuFileMetadataIds(osuFilePath: string): OsuFileMetadataIds {
  const raw = fs.readFileSync(osuFilePath)
  const headerText = raw.subarray(0, 8192).toString('utf-8')
  let beatmapId: number | null = null
  let beatmapsetId: number | null = null
  let version: string | undefined

  for (const line of headerText.split(/\r?\n/)) {
    const trimmed = line.trim()
    if (
      /^\[(?:HitObjects|TimingPoints|Events)\]$/i.test(trimmed) &&
      (beatmapId !== null || beatmapsetId !== null)
    ) {
      break
    }
    const bmMatch = trimmed.match(/^BeatmapID\s*:\s*(-?\d+)$/i)
    if (bmMatch) {
      const parsed = parseInt(bmMatch[1], 10)
      if (!Number.isNaN(parsed)) beatmapId = parsed
      continue
    }
    const setMatch = trimmed.match(/^BeatmapSetID\s*:\s*(-?\d+)$/i)
    if (setMatch) {
      const parsed = parseInt(setMatch[1], 10)
      if (!Number.isNaN(parsed)) beatmapsetId = parsed
      continue
    }
    const vMatch = trimmed.match(/^Version\s*:\s*(.+)$/i)
    if (vMatch) {
      version = vMatch[1].trim()
    }
  }

  return { beatmapId, beatmapsetId, version }
}

export function extractTier1FolderBeatmapsetId(folderName: string): number | null {
  const match = folderName.match(/^(\d+)(?:$|\s)/)
  if (!match) return null
  const parsed = parseInt(match[1], 10)
  return !Number.isNaN(parsed) && parsed > 0 ? parsed : null
}

const TIER2_PATTERNS: readonly RegExp[] = [
  /^n(\d+)(?:$|\s|[-_(])/i,
  /^(\d+)n(?:$|\s|[-_(])/i,
  /^\[(\d+)\](?:$|\s|[-_])/i,
  /^(\d+)[-_](?:\d+$|\S)/
]

export function extractTier2CandidateBeatmapsetId(folderName: string): number | null {
  if (extractTier1FolderBeatmapsetId(folderName) !== null) {
    return null
  }
  for (const pattern of TIER2_PATTERNS) {
    const match = folderName.match(pattern)
    if (match) {
      const parsed = parseInt(match[1], 10)
      if (!Number.isNaN(parsed) && parsed > 0) {
        return parsed
      }
    }
  }
  return null
}

function listFolderOsuFilesSafe(folderPath: string): string[] {
  try {
    const entries = fs.readdirSync(folderPath, { withFileTypes: true }) as unknown as Array<
      fs.Dirent | string
    >
    const osuPaths: string[] = []
    for (const entry of entries) {
      if (typeof entry === 'string') {
        if (/\.osu$/i.test(entry)) {
          osuPaths.push(path.join(folderPath, entry))
        }
      } else if (entry.isFile() && /\.osu$/i.test(entry.name)) {
        osuPaths.push(path.join(folderPath, entry.name))
      }
    }
    return osuPaths
  } catch {
    return []
  }
}

export function resolveStableFolderBeatmapsetId(
  songsPath: string,
  folderName: string,
  preloadedOsuFilePaths?: string[]
): number | null {
  const tier1 = extractTier1FolderBeatmapsetId(folderName)
  if (tier1 !== null) {
    return tier1
  }

  const tier2Candidate = extractTier2CandidateBeatmapsetId(folderName)
  if (tier2Candidate === null) {
    return null
  }

  const folderPath = path.join(songsPath, folderName)
  const osuFilePaths = preloadedOsuFilePaths ?? listFolderOsuFilesSafe(folderPath)
  if (osuFilePaths.length === 0) {
    return null
  }

  let positiveSetId: number | null = null
  let hasExplicitNonPositiveSetId = false
  let hasExplicitNonPositiveBeatmapId = false

  for (const osuFilePath of osuFilePaths) {
    try {
      const { beatmapId, beatmapsetId } = parseOsuFileMetadataIds(osuFilePath)
      if (beatmapsetId !== null) {
        if (beatmapsetId > 0) {
          if (positiveSetId === null) {
            positiveSetId = beatmapsetId
          }
        } else {
          hasExplicitNonPositiveSetId = true
        }
      }
      if (beatmapId !== null && beatmapId <= 0) {
        hasExplicitNonPositiveBeatmapId = true
      }
    } catch {
      return null
    }
  }

  if (hasExplicitNonPositiveSetId) {
    return null
  }

  if (positiveSetId !== null) {
    return positiveSetId
  }

  if (hasExplicitNonPositiveBeatmapId) {
    return null
  }

  return tier2Candidate
}
