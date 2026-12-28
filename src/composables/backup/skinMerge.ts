import type { ClientSourceType, SkinRecord } from '@/bindings/tauri'

export interface MergedSkinViewItem extends Omit<SkinRecord, 'source'> {
  source: ClientSourceType | 'both'
  mergedIds: string[]
  hasNameConflict: boolean
}

export interface SkinMergeOptions {
  mergeEnabled: boolean
  canMerge: boolean
}

function getNormalizedName(record: SkinRecord): string {
  if (record.normalizedName && record.normalizedName.length > 0) {
    return record.normalizedName
  }
  return record.name.normalize('NFC').trim().toLowerCase().replace(/\s+/g, ' ')
}

function compareSkinsDeterministic(a: SkinRecord, b: SkinRecord): number {
  if (b.totalBytes !== a.totalBytes) return b.totalBytes - a.totalBytes
  if (b.fileCount !== a.fileCount) return b.fileCount - a.fileCount
  if (a.id < b.id) return -1
  if (a.id > b.id) return 1
  return 0
}

function isMeaningfulCreator(creator: string | null | undefined): boolean {
  if (!creator) return false
  const trimmed = creator.trim()
  return trimmed.length > 0 && trimmed.toLowerCase() !== 'unknown'
}

function pickMergedCreator(primary: string, secondary: string): string {
  if (isMeaningfulCreator(primary)) return primary
  if (isMeaningfulCreator(secondary)) return secondary
  return primary || secondary || ''
}

function computeNameConflictIds(records: readonly SkinRecord[]): Set<string> {
  const byNormName = new Map<string, SkinRecord[]>()
  for (const r of records) {
    const key = getNormalizedName(r)
    const bucket = byNormName.get(key)
    if (bucket) {
      bucket.push(r)
    } else {
      byNormName.set(key, [r])
    }
  }

  const conflictIds = new Set<string>()
  for (const bucket of byNormName.values()) {
    if (bucket.length < 2) continue
    for (const r of bucket) {
      const hasConflict = bucket.some(
        (other) =>
          other.id !== r.id &&
          (!r.contentFingerprint ||
            !other.contentFingerprint ||
            r.contentFingerprint !== other.contentFingerprint)
      )
      if (hasConflict) {
        conflictIds.add(r.id)
      }
    }
  }
  return conflictIds
}

export function buildDisplaySkins(
  records: readonly SkinRecord[],
  options: SkinMergeOptions
): MergedSkinViewItem[] {
  const conflictIds = computeNameConflictIds(records)

  if (!options.mergeEnabled || !options.canMerge) {
    return records.map((r) => ({
      ...r,
      mergedIds: [r.id],
      hasNameConflict: conflictIds.has(r.id)
    }))
  }

  const groups = new Map<string, { lazer: SkinRecord[]; stable: SkinRecord[] }>()
  for (const r of records) {
    if (!r.contentFingerprint) continue
    const key = `${getNormalizedName(r)}\0${r.contentFingerprint}`
    let group = groups.get(key)
    if (!group) {
      group = { lazer: [], stable: [] }
      groups.set(key, group)
    }
    if (r.source === 'lazer') {
      group.lazer.push(r)
    } else if (r.source === 'stable') {
      group.stable.push(r)
    }
  }

  const pairedStableIds = new Set<string>()
  const lazerPairMap = new Map<string, SkinRecord>()

  for (const group of groups.values()) {
    if (group.lazer.length === 0 || group.stable.length === 0) continue
    const sortedLazer = [...group.lazer].sort(compareSkinsDeterministic)
    const sortedStable = [...group.stable].sort(compareSkinsDeterministic)
    const pairCount = Math.min(sortedLazer.length, sortedStable.length)
    for (let i = 0; i < pairCount; i++) {
      const l = sortedLazer[i]
      const s = sortedStable[i]
      pairedStableIds.add(s.id)
      lazerPairMap.set(l.id, s)
    }
  }

  const result: MergedSkinViewItem[] = []
  for (const r of records) {
    if (pairedStableIds.has(r.id)) continue
    const pairedStable = lazerPairMap.get(r.id)
    if (pairedStable) {
      result.push({
        ...r,
        source: 'both',
        creator: pickMergedCreator(r.creator, pairedStable.creator),
        mergedIds: [r.id, pairedStable.id],
        hasNameConflict: conflictIds.has(r.id)
      })
    } else {
      result.push({
        ...r,
        mergedIds: [r.id],
        hasNameConflict: conflictIds.has(r.id)
      })
    }
  }

  result.sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0))
  return result
}

export function isMergedSkinSelected(
  item: MergedSkinViewItem,
  selectedIds: readonly string[]
): boolean {
  const idSet = new Set(selectedIds)
  return item.mergedIds.some((id) => idSet.has(id))
}

export function toggleMergedSkinSelection(
  item: MergedSkinViewItem,
  checked: boolean,
  selectedIds: readonly string[]
): string[] {
  const next = new Set(selectedIds)
  if (checked) {
    for (const id of item.mergedIds) {
      next.add(id)
    }
  } else {
    for (const id of item.mergedIds) {
      next.delete(id)
    }
  }
  return Array.from(next)
}

export function toggleSelectSkinsBySource(
  target: 'stable' | 'lazer',
  visibleItems: readonly MergedSkinViewItem[],
  selectedIds: readonly string[]
): string[] {
  const otherSource = target === 'stable' ? 'lazer' : 'stable'
  const matching = visibleItems.filter((s) => s.source === 'both' || s.source === target)
  const otherExclusive = visibleItems.filter((s) => s.source === otherSource)

  const isCurrentlyTarget =
    matching.length > 0 &&
    matching.every((s) => isMergedSkinSelected(s, selectedIds)) &&
    !otherExclusive.some((s) => isMergedSkinSelected(s, selectedIds))

  const next = new Set(selectedIds)
  if (isCurrentlyTarget) {
    for (const item of matching) {
      for (const id of item.mergedIds) {
        next.delete(id)
      }
    }
  } else {
    for (const item of otherExclusive) {
      for (const id of item.mergedIds) {
        next.delete(id)
      }
    }
    for (const item of matching) {
      for (const id of item.mergedIds) {
        next.add(id)
      }
    }
  }
  return Array.from(next)
}

export function resolveEffectivePreviewSkins(
  records: readonly SkinRecord[],
  selectedIds: readonly string[],
  options: SkinMergeOptions
): MergedSkinViewItem[] {
  return buildDisplaySkins(records, options).filter((item) =>
    isMergedSkinSelected(item, selectedIds)
  )
}

export function resolveSelectedRequestSkinIds(
  records: readonly SkinRecord[],
  selectedIds: readonly string[],
  options: SkinMergeOptions
): string[] {
  const expanded = new Set<string>()
  for (const item of buildDisplaySkins(records, options)) {
    if (isMergedSkinSelected(item, selectedIds)) {
      for (const id of item.mergedIds) {
        expanded.add(id)
      }
    }
  }
  return Array.from(expanded)
}
