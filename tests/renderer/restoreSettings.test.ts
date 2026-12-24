import { describe, it, expect, beforeEach } from 'vitest'
import { useRestoreSettings } from '../../src/composables/useRestoreSettings'

describe('useRestoreSettings composable', () => {
  beforeEach(() => {
    const store = new Map<string, string>()
    const mockStorage: Storage = {
      getItem: (k: string) => store.get(k) ?? null,
      setItem: (k: string, v: string) => store.set(k, v),
      removeItem: (k: string) => store.delete(k),
      clear: () => store.clear(),
      key: (i: number) => Array.from(store.keys())[i] ?? null,
      length: 0
    }
    Object.defineProperty(globalThis, 'localStorage', {
      value: mockStorage,
      writable: true,
      configurable: true
    })
    localStorage.clear()
  })

  it('provides sensible default restore policies', () => {
    const { skinConflictPolicy, smartScoreMerge, collectionMergeMode } = useRestoreSettings()
    expect(skinConflictPolicy.value).toBe('skip')
    expect(smartScoreMerge.value).toBe(true)
    expect(collectionMergeMode.value).toBe('union')
  })

  it('allows updating restore policies and resets back to defaults', () => {
    const { skinConflictPolicy, smartScoreMerge, collectionMergeMode, isRestoreDefault, resetDefaults } =
      useRestoreSettings()

    expect(isRestoreDefault.value).toBe(true)

    skinConflictPolicy.value = 'overwrite'
    smartScoreMerge.value = false
    collectionMergeMode.value = 'source_only'

    expect(skinConflictPolicy.value).toBe('overwrite')
    expect(smartScoreMerge.value).toBe(false)
    expect(collectionMergeMode.value).toBe('source_only')
    expect(isRestoreDefault.value).toBe(false)

    resetDefaults()

    expect(skinConflictPolicy.value).toBe('skip')
    expect(smartScoreMerge.value).toBe(true)
    expect(collectionMergeMode.value).toBe('union')
    expect(isRestoreDefault.value).toBe(true)
  })

  it('hydrates restore policies from backend AppSettings', () => {
    const {
      skinConflictPolicy,
      smartScoreMerge,
      collectionMergeMode,
      syncFromBackend
    } = useRestoreSettings()

    syncFromBackend({
      skinConflictPolicy: 'overwrite',
      smartScoreMerge: false,
      collectionMergeMode: 'target_override'
    })

    expect(skinConflictPolicy.value).toBe('overwrite')
    expect(smartScoreMerge.value).toBe(false)
    expect(collectionMergeMode.value).toBe('target_override')
  })
})
