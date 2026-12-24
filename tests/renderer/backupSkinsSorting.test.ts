import { describe, it, expect } from 'vitest'
import type { SkinRecord } from '../../src/bindings/tauri'

const CLASSIFICATION_ORDER: Record<string, number> = {
  universal: 1,
  partial_stable: 2,
  lazer_only: 3
}

type SkinSortColumn =
  | 'name'
  | 'creator'
  | 'fileCount'
  | 'totalBytes'
  | 'source'
  | 'classification'

function sortSkins(
  skins: SkinRecord[],
  col: SkinSortColumn | null,
  order: 'asc' | 'desc'
): SkinRecord[] {
  if (!col) return skins

  const dir = order === 'asc' ? 1 : -1
  return [...skins].sort((a, b) => {
    let cmp = 0
    switch (col) {
      case 'name':
        cmp = a.name.localeCompare(b.name, undefined, { sensitivity: 'base', numeric: true })
        break
      case 'creator':
        cmp = (a.creator || '').localeCompare(b.creator || '', undefined, {
          sensitivity: 'base',
          numeric: true
        })
        break
      case 'fileCount':
        cmp = a.fileCount - b.fileCount
        break
      case 'totalBytes':
        cmp = a.totalBytes - b.totalBytes
        break
      case 'source':
        cmp = a.source.localeCompare(b.source)
        break
      case 'classification': {
        const orderA = CLASSIFICATION_ORDER[a.classification] ?? 99
        const orderB = CLASSIFICATION_ORDER[b.classification] ?? 99
        cmp = orderA - orderB
        break
      }
    }

    if (cmp === 0) {
      return a.name.localeCompare(b.name, undefined, { sensitivity: 'base', numeric: true })
    }
    return cmp * dir
  })
}

describe('BackupSkinsTab sorting logic', () => {
  const mockSkins: SkinRecord[] = [
    {
      id: 'skin-1',
      name: 'Yugen Skin 10',
      creator: 'Garin',
      source: 'stable',
      classification: 'universal',
      fileCount: 150,
      totalBytes: 25_000_000,
      folderOrHashPath: 'Yugen',
      isProtected: false,
      deletePending: false
    },
    {
      id: 'skin-2',
      name: 'Yugen Skin 2',
      creator: 'Aristia',
      source: 'lazer',
      classification: 'lazer_only',
      fileCount: 45,
      totalBytes: 8_000_000,
      folderOrHashPath: 'hash_123',
      isProtected: false,
      deletePending: false
    },
    {
      id: 'skin-3',
      name: 'Beforempt Skin',
      creator: 'WhiteCat',
      source: 'stable',
      classification: 'partial_stable',
      fileCount: 220,
      totalBytes: 42_000_000,
      folderOrHashPath: 'Beforempt',
      isProtected: false,
      deletePending: false
    }
  ]

  it('sorts by name naturally (Skin 2 before Skin 10 in asc order)', () => {
    const sortedAsc = sortSkins(mockSkins, 'name', 'asc')
    expect(sortedAsc.map((s) => s.name)).toEqual([
      'Beforempt Skin',
      'Yugen Skin 2',
      'Yugen Skin 10'
    ])

    const sortedDesc = sortSkins(mockSkins, 'name', 'desc')
    expect(sortedDesc.map((s) => s.name)).toEqual([
      'Yugen Skin 10',
      'Yugen Skin 2',
      'Beforempt Skin'
    ])
  })

  it('sorts by creator in asc and desc order', () => {
    const sortedAsc = sortSkins(mockSkins, 'creator', 'asc')
    expect(sortedAsc.map((s) => s.creator)).toEqual(['Aristia', 'Garin', 'WhiteCat'])

    const sortedDesc = sortSkins(mockSkins, 'creator', 'desc')
    expect(sortedDesc.map((s) => s.creator)).toEqual(['WhiteCat', 'Garin', 'Aristia'])
  })

  it('sorts by totalBytes (size) correctly', () => {
    const sortedDesc = sortSkins(mockSkins, 'totalBytes', 'desc')
    expect(sortedDesc.map((s) => s.id)).toEqual(['skin-3', 'skin-1', 'skin-2'])

    const sortedAsc = sortSkins(mockSkins, 'totalBytes', 'asc')
    expect(sortedAsc.map((s) => s.id)).toEqual(['skin-2', 'skin-1', 'skin-3'])
  })

  it('sorts by fileCount correctly', () => {
    const sortedDesc = sortSkins(mockSkins, 'fileCount', 'desc')
    expect(sortedDesc.map((s) => s.id)).toEqual(['skin-3', 'skin-1', 'skin-2'])

    const sortedAsc = sortSkins(mockSkins, 'fileCount', 'asc')
    expect(sortedAsc.map((s) => s.id)).toEqual(['skin-2', 'skin-1', 'skin-3'])
  })

  it('sorts by classification hierarchy (universal -> partial_stable -> lazer_only)', () => {
    const sortedAsc = sortSkins(mockSkins, 'classification', 'asc')
    expect(sortedAsc.map((s) => s.classification)).toEqual([
      'universal',
      'partial_stable',
      'lazer_only'
    ])

    const sortedDesc = sortSkins(mockSkins, 'classification', 'desc')
    expect(sortedDesc.map((s) => s.classification)).toEqual([
      'lazer_only',
      'partial_stable',
      'universal'
    ])
  })

  it('sorts by source client (stable vs lazer)', () => {
    const sortedAsc = sortSkins(mockSkins, 'source', 'asc')
    expect(sortedAsc.map((s) => s.source)).toEqual(['lazer', 'stable', 'stable'])

    const sortedDesc = sortSkins(mockSkins, 'source', 'desc')
    expect(sortedDesc.map((s) => s.source)).toEqual(['stable', 'stable', 'lazer'])
  })
})
