import { describe, it, expect } from 'vitest'

interface MergedSkinRecord {
  id: string
  name: string
  source: 'stable' | 'lazer' | 'both'
  mergedIds?: string[]
}

function isSourceMatch(skin: MergedSkinRecord, target: 'stable' | 'lazer'): boolean {
  if (skin.source === 'both') return true
  return skin.source === target
}

function isSkinSelected(skin: MergedSkinRecord, selectedIds: string[]): boolean {
  if (skin.mergedIds && skin.mergedIds.length > 0) {
    return skin.mergedIds.some((id) => selectedIds.includes(id))
  }
  return selectedIds.includes(skin.id)
}

function computeSelectionState(skins: MergedSkinRecord[], selectedIds: string[]) {
  const filteredStableSkins = skins.filter((s) => isSourceMatch(s, 'stable'))
  const filteredLazerSkins = skins.filter((s) => isSourceMatch(s, 'lazer'))

  const isAllStableSelected =
    filteredStableSkins.length > 0 &&
    filteredStableSkins.every((s) => isSkinSelected(s, selectedIds)) &&
    !skins.some((s) => s.source === 'lazer' && isSkinSelected(s, selectedIds))

  const isAllLazerSelected =
    filteredLazerSkins.length > 0 &&
    filteredLazerSkins.every((s) => isSkinSelected(s, selectedIds)) &&
    !skins.some((s) => s.source === 'stable' && isSkinSelected(s, selectedIds))

  return {
    filteredStableSkins,
    filteredLazerSkins,
    isAllStableSelected,
    isAllLazerSelected
  }
}

function toggleSelectSource(
  target: 'stable' | 'lazer',
  skins: MergedSkinRecord[],
  selectedIds: string[]
): string[] {
  const state = computeSelectionState(skins, selectedIds)
  const isCurrentlyTarget =
    target === 'stable' ? state.isAllStableSelected : state.isAllLazerSelected

  const newSelected = new Set(selectedIds)

  if (isCurrentlyTarget) {
    const matching = target === 'stable' ? state.filteredStableSkins : state.filteredLazerSkins
    for (const skin of matching) {
      newSelected.delete(skin.id)
      if (skin.mergedIds) {
        for (const mid of skin.mergedIds) {
          newSelected.delete(mid)
        }
      }
    }
  } else {
    const targetMatching =
      target === 'stable' ? state.filteredStableSkins : state.filteredLazerSkins
    const otherExclusive = skins.filter(
      (s) => s.source === (target === 'stable' ? 'lazer' : 'stable')
    )

    for (const skin of otherExclusive) {
      newSelected.delete(skin.id)
      if (skin.mergedIds) {
        for (const mid of skin.mergedIds) {
          newSelected.delete(mid)
        }
      }
    }

    for (const skin of targetMatching) {
      newSelected.add(skin.id)
      if (skin.mergedIds) {
        for (const mid of skin.mergedIds) {
          newSelected.add(mid)
        }
      }
    }
  }

  return Array.from(newSelected)
}

describe('BackupSkinsTab Quick Selection logic', () => {
  const mockSkins: MergedSkinRecord[] = [
    { id: 's1', name: 'Stable Only Skin 1', source: 'stable', mergedIds: ['s1'] },
    { id: 's2', name: 'Stable Only Skin 2', source: 'stable', mergedIds: ['s2'] },
    { id: 'b1', name: 'Both Clients Skin', source: 'both', mergedIds: ['b1-stable', 'b1-lazer'] },
    { id: 'l1', name: 'Lazer Only Skin 1', source: 'lazer', mergedIds: ['l1'] },
    { id: 'l2', name: 'Lazer Only Skin 2', source: 'lazer', mergedIds: ['l2'] }
  ]

  it('correctly matches skin sources', () => {
    expect(isSourceMatch(mockSkins[0], 'stable')).toBe(true)
    expect(isSourceMatch(mockSkins[0], 'lazer')).toBe(false)

    expect(isSourceMatch(mockSkins[2], 'stable')).toBe(true)
    expect(isSourceMatch(mockSkins[2], 'lazer')).toBe(true)

    expect(isSourceMatch(mockSkins[3], 'stable')).toBe(false)
    expect(isSourceMatch(mockSkins[3], 'lazer')).toBe(true)
  })

  it('selects all skins from osu!stable including merged skins', () => {
    const result = toggleSelectSource('stable', mockSkins, [])
    expect(result).toContain('s1')
    expect(result).toContain('s2')
    expect(result).toContain('b1')
    expect(result).toContain('b1-stable')
    expect(result).toContain('b1-lazer')
    expect(result).not.toContain('l1')
    expect(result).not.toContain('l2')

    const state = computeSelectionState(mockSkins, result)
    expect(state.isAllStableSelected).toBe(true)
    expect(state.isAllLazerSelected).toBe(false)
  })

  it('toggles off stable selection when clicked again', () => {
    const selected = toggleSelectSource('stable', mockSkins, [])
    const toggledOff = toggleSelectSource('stable', mockSkins, selected)
    expect(toggledOff).toHaveLength(0)

    const state = computeSelectionState(mockSkins, toggledOff)
    expect(state.isAllStableSelected).toBe(false)
    expect(state.isAllLazerSelected).toBe(false)
  })

  it('switches cleanly from stable to lazer selection', () => {
    const stableSelected = toggleSelectSource('stable', mockSkins, [])
    const lazerSelected = toggleSelectSource('lazer', mockSkins, stableSelected)

    expect(lazerSelected).toContain('l1')
    expect(lazerSelected).toContain('l2')
    expect(lazerSelected).toContain('b1')
    expect(lazerSelected).not.toContain('s1')
    expect(lazerSelected).not.toContain('s2')

    const state = computeSelectionState(mockSkins, lazerSelected)
    expect(state.isAllLazerSelected).toBe(true)
    expect(state.isAllStableSelected).toBe(false)
  })

  it('narrows down to client selection when all skins are currently selected', () => {
    const allIds = ['s1', 's2', 'b1', 'b1-stable', 'b1-lazer', 'l1', 'l2']
    const stateAll = computeSelectionState(mockSkins, allIds)
    // When all are selected, neither client button should claim exclusive selection
    expect(stateAll.isAllStableSelected).toBe(false)
    expect(stateAll.isAllLazerSelected).toBe(false)

    // Clicking stable narrows down to stable
    const narrowedToStable = toggleSelectSource('stable', mockSkins, allIds)
    expect(narrowedToStable).not.toContain('l1')
    expect(narrowedToStable).not.toContain('l2')
    expect(narrowedToStable).toContain('s1')
    expect(narrowedToStable).toContain('s2')
    expect(narrowedToStable).toContain('b1')

    const stateNarrowed = computeSelectionState(mockSkins, narrowedToStable)
    expect(stateNarrowed.isAllStableSelected).toBe(true)
    expect(stateNarrowed.isAllLazerSelected).toBe(false)
  })
})
