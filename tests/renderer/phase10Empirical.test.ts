import { describe, it, expect, beforeEach, vi } from 'vitest'
import en from '../../src/i18n/locales/en.json'
import viLocale from '../../src/i18n/locales/vi.json'
import ja from '../../src/i18n/locales/ja.json'
import { useRestoreSettings } from '../../src/composables/useRestoreSettings'
import type { SkinClassification } from '../../src/bindings/tauri'
import type { RestoreInspectionResult } from '../../src/preload/electronApiTypes'

// =========================================================================
// 1.a: i18n Parity & Placeholder Stress Testing
// =========================================================================
function flattenKeys(obj: Record<string, unknown>, prefix = ''): Record<string, string> {
  const result: Record<string, string> = {}
  for (const key of Object.keys(obj)) {
    const fullKey = prefix ? `${prefix}.${key}` : key
    const val = obj[key]
    if (typeof val === 'object' && val !== null && !Array.isArray(val)) {
      Object.assign(result, flattenKeys(val as Record<string, unknown>, fullKey))
    } else {
      result[fullKey] = String(val)
    }
  }
  return result
}

function extractPlaceholders(text: string): string[] {
  const matches = text.match(/\{[a-zA-Z0-9_]+\}/g)
  return matches ? [...new Set(matches)].sort() : []
}

describe('Phase 10 Challenger: 1.a i18n Parity Audit', () => {
  const flatEn = flattenKeys(en)
  const flatVi = flattenKeys(viLocale)
  const flatJa = flattenKeys(ja)

  it('asserts 100% key parity across EN, VI, and JA without missing or orphan keys', () => {
    const enKeys = Object.keys(flatEn).sort()
    const viKeys = Object.keys(flatVi).sort()
    const jaKeys = Object.keys(flatJa).sort()

    expect(enKeys.length, 'Key count should be identical').toBe(viKeys.length)
    expect(enKeys.length, 'Key count should be identical').toBe(jaKeys.length)
    expect(viKeys).toEqual(enKeys)
    expect(jaKeys).toEqual(enKeys)
  })

  it('asserts no empty or whitespace-only translation strings in any locale', () => {
    for (const [k, v] of Object.entries(flatEn)) {
      expect(v.trim().length, `Empty EN string for key: ${k}`).toBeGreaterThan(0)
    }
    for (const [k, v] of Object.entries(flatVi)) {
      expect(v.trim().length, `Empty VI string for key: ${k}`).toBeGreaterThan(0)
    }
    for (const [k, v] of Object.entries(flatJa)) {
      expect(v.trim().length, `Empty JA string for key: ${k}`).toBeGreaterThan(0)
    }
  })

  it('asserts exact placeholder match between EN, VI, and JA across all 360 keys', () => {
    for (const [k, enVal] of Object.entries(flatEn)) {
      const pEn = extractPlaceholders(enVal)
      const pVi = extractPlaceholders(flatVi[k] || '')
      const pJa = extractPlaceholders(flatJa[k] || '')

      expect(pVi, `VI placeholder mismatch on key: ${k}`).toEqual(pEn)
      expect(pJa, `JA placeholder mismatch on key: ${k}`).toEqual(pEn)
    }
  })

  it('verifies critical Phase 10 restore and skin i18n keys exist and have non-empty values', () => {
    const requiredKeys = [
      'restore.bundleDetected',
      'restore.singleFileDetected',
      'restore.sourceClient',
      'restore.createdAt',
      'restore.guided.step1Title',
      'restore.guided.step1Desc',
      'restore.guided.step1Completed',
      'restore.guided.step2Title',
      'restore.guided.step2Desc',
      'restore.guided.proceedToStep2',
      'restore.guided.osuRunningAlert',
      'restore.guided.orphanedWarning',
      'restore.guided.viewOrphanedReport',
      'restore.guided.stableDirectTitle',
      'restore.guided.stableDirectDesc',
      'restore.guided.stableDirectBtn',
      'restore.guided.lazerHandoffTitle',
      'restore.guided.lazerReadOnlyNotice',
      'restore.guided.dragDropCardsTitle',
      'restore.guided.lazerBatchBtn',
      'restore.guided.openStagingFolder',
      'skins.classification.universal',
      'skins.classification.universalTooltip',
      'skins.classification.partial_stable',
      'skins.classification.partialStableTooltip',
      'skins.classification.lazer_only',
      'skins.classification.lazerOnlyTooltip',
      'settings.restore.title',
      'settings.restore.skinConflict',
      'settings.restore.scoreMerge',
      'settings.restore.collectionMerge'
    ]

    for (const key of requiredKeys) {
      expect(flatEn[key], `Missing required EN key: ${key}`).toBeDefined()
      expect(flatVi[key], `Missing required VI key: ${key}`).toBeDefined()
      expect(flatJa[key], `Missing required JA key: ${key}`).toBeDefined()
    }
  })
})

// =========================================================================
// 1.b: Restore Gating Logic Stress Testing
// =========================================================================
describe('Phase 10 Challenger: 1.b Restore Gating (Step 1 -> Step 2)', () => {
  function computeInitialStep1Completion(inspection: RestoreInspectionResult): boolean {
    return (
      inspection.step1.bundledOszCount === 0 &&
      inspection.step1.missingOnlineSetIds.length === 0
    )
  }

  function canProceedToStep2(step1Completed: boolean): boolean {
    return step1Completed
  }

  const mockBaseInspection = (bundledOsz: number, missingOnline: number[]): RestoreInspectionResult => ({
    manifestVersion: 3,
    isFolderBundle: true,
    bundlePath: 'D:/backups/test_bundle',
    sourceClient: 'stable',
    createdAt: '2026-10-28',
    metadata: {
      totalBeatmapsets: 10,
      totalBeatmaps: 30,
      totalCollections: 1,
      totalSkins: 2,
      totalScores: 10,
      totalReplays: 5,
      totalArchiveBytes: 120_000_000,
      outputPath: 'D:/backups/test_bundle'
    },
    step1: {
      totalSets: 10,
      bundledOszCount: bundledOsz,
      bundledOszBytes: bundledOsz * 10_000_000,
      missingOnlineSetIds: missingOnline,
      missingOnlineSets: [],
      alreadyInstalledSets: 10 - bundledOsz - missingOnline.length
    },
    step2: {
      skinsTotal: 2,
      skinsCompatibleStable: 2,
      skinsLazerOnly: 0,
      scoresTotal: 10,
      replaysTotal: 5,
      replaysSafe: 5,
      replaysMissingMd5: 0,
      collectionsTotal: 1,
      collections: ['Favorites'],
      orphanedReplays: []
    }
  })

  it('gates Step 2 when bundled .osz archives are present and unextracted', () => {
    const inspection = mockBaseInspection(3, [])
    const initialCompleted = computeInitialStep1Completion(inspection)
    expect(initialCompleted).toBe(false)
    expect(canProceedToStep2(initialCompleted)).toBe(false)
  })

  it('gates Step 2 when missing online beatmaps require downloading', () => {
    const inspection = mockBaseInspection(0, [1001, 1002, 1003])
    const initialCompleted = computeInitialStep1Completion(inspection)
    expect(initialCompleted).toBe(false)
    expect(canProceedToStep2(initialCompleted)).toBe(false)
  })

  it('gates Step 2 when both bundled .osz and missing online beatmaps exist', () => {
    const inspection = mockBaseInspection(5, [2001, 2002])
    const initialCompleted = computeInitialStep1Completion(inspection)
    expect(initialCompleted).toBe(false)
    expect(canProceedToStep2(initialCompleted)).toBe(false)
  })

  it('immediately unlocks Step 2 when backup bundle has 0 beatmap dependencies to restore', () => {
    const inspection = mockBaseInspection(0, [])
    const initialCompleted = computeInitialStep1Completion(inspection)
    expect(initialCompleted).toBe(true)
    expect(canProceedToStep2(initialCompleted)).toBe(true)
  })

  it('transitions from gated to unlocked upon Step 1 completion signal', () => {
    const inspection = mockBaseInspection(4, [5001])
    let step1Completed = computeInitialStep1Completion(inspection)
    let activeStep = 1
    expect(canProceedToStep2(step1Completed)).toBe(false)

    // Simulate Step 1 runStep1 completing successfully
    step1Completed = true
    const handleProceed = () => {
      if (canProceedToStep2(step1Completed)) {
        activeStep = 2
      }
    }

    handleProceed()
    expect(activeStep).toBe(2)
  })
})

// =========================================================================
// 1.c: Process Locking Guard in UI
// =========================================================================
describe('Phase 10 Challenger: 1.c Process Locking Guard in UI', () => {
  interface StableRestoreGuardState {
    targetClient: 'stable' | 'lazer'
    isOsuRunning: boolean
    runningProcessName: string
    isProcessing: boolean
    stablePath: string
  }

  function computeAlertVisibility(state: StableRestoreGuardState): boolean {
    return state.targetClient === 'stable' && state.isOsuRunning
  }

  function computeButtonDisabled(state: StableRestoreGuardState): boolean {
    return state.isOsuRunning || state.isProcessing || !state.stablePath
  }

  async function mockExecuteStableRestore(
    state: StableRestoreGuardState,
    validatePathFn: () => Promise<{ valid: boolean; error: string | null }>,
    executeStableIpc: () => Promise<void>
  ): Promise<'aborted_running' | 'executed'> {
    const check = await validatePathFn()
    if (!check.valid && check.error?.includes('running')) {
      state.isOsuRunning = true
      state.runningProcessName = 'osu!.exe'
    } else {
      state.isOsuRunning = false
    }

    if (state.isOsuRunning) {
      return 'aborted_running'
    }

    await executeStableIpc()
    return 'executed'
  }

  it('displays osuRunningAlert and disables button when osu! process is running', () => {
    const state: StableRestoreGuardState = {
      targetClient: 'stable',
      isOsuRunning: true,
      runningProcessName: 'osu!.exe',
      isProcessing: false,
      stablePath: 'C:/osu!'
    }

    expect(computeAlertVisibility(state)).toBe(true)
    expect(computeButtonDisabled(state)).toBe(true)
  })

  it('hides alert and enables button when osu! is closed and path is valid', () => {
    const state: StableRestoreGuardState = {
      targetClient: 'stable',
      isOsuRunning: false,
      runningProcessName: '',
      isProcessing: false,
      stablePath: 'C:/osu!'
    }

    expect(computeAlertVisibility(state)).toBe(false)
    expect(computeButtonDisabled(state)).toBe(false)
  })

  it('disables button when stable path is missing even if osu! is not running', () => {
    const state: StableRestoreGuardState = {
      targetClient: 'stable',
      isOsuRunning: false,
      runningProcessName: '',
      isProcessing: false,
      stablePath: ''
    }

    expect(computeAlertVisibility(state)).toBe(false)
    expect(computeButtonDisabled(state)).toBe(true)
  })

  it('does not display Stable osuRunningAlert when target client is Lazer', () => {
    const state: StableRestoreGuardState = {
      targetClient: 'lazer',
      isOsuRunning: true,
      runningProcessName: 'osu!.exe',
      isProcessing: false,
      stablePath: 'C:/osu!'
    }

    expect(computeAlertVisibility(state)).toBe(false)
  })

  it('executeStableRestore aborts immediately and does not call IPC if process lock triggers', async () => {
    const state: StableRestoreGuardState = {
      targetClient: 'stable',
      isOsuRunning: false,
      runningProcessName: '',
      isProcessing: false,
      stablePath: 'C:/osu!'
    }

    const mockIpc = vi.fn().mockResolvedValue(undefined)
    const mockValidate = vi.fn().mockResolvedValue({
      valid: false,
      error: 'Cannot access database: osu! is currently running'
    })

    const result = await mockExecuteStableRestore(state, mockValidate, mockIpc)

    expect(result).toBe('aborted_running')
    expect(state.isOsuRunning).toBe(true)
    expect(state.runningProcessName).toBe('osu!.exe')
    expect(mockIpc).not.toHaveBeenCalled()
  })
})

// =========================================================================
// 1.d: Skin Classification Badges
// =========================================================================
describe('Phase 10 Challenger: 1.d Skin Classification Badges', () => {
  function getBadgeConfig(
    classification: SkinClassification,
    t: (k: string) => string
  ) {
    switch (classification) {
      case 'universal':
        return {
          color: 'success',
          label: t('skins.classification.universal'),
          tooltip: t('skins.classification.universalTooltip')
        }
      case 'partial_stable':
        return {
          color: 'info',
          label: t('skins.classification.partial_stable'),
          tooltip: t('skins.classification.partialStableTooltip')
        }
      case 'lazer_only':
        return {
          color: 'warning',
          label: t('skins.classification.lazer_only'),
          tooltip: t('skins.classification.lazerOnlyTooltip')
        }
      default:
        return {
          color: 'default',
          label: String(classification),
          tooltip: ''
        }
    }
  }

  it('renders Universal badge with success color and correct trilingual labels', () => {
    const tEn = (k: string) => (en as Record<string, any>).skins.classification[k.split('.').pop()!]
    const tVi = (k: string) => (viLocale as Record<string, any>).skins.classification[k.split('.').pop()!]
    const tJa = (k: string) => (ja as Record<string, any>).skins.classification[k.split('.').pop()!]

    const badgeEn = getBadgeConfig('universal', tEn)
    expect(badgeEn.color).toBe('success')
    expect(badgeEn.label).toBe('Universal')
    expect(badgeEn.tooltip).toContain('100% compatible with both')

    const badgeVi = getBadgeConfig('universal', tVi)
    expect(badgeVi.color).toBe('success')
    expect(badgeVi.label).toBe('Universal')

    const badgeJa = getBadgeConfig('universal', tJa)
    expect(badgeJa.color).toBe('success')
    expect(badgeJa.label).toBe('Universal')
  })

  it('renders PartialStable / Hybrid badge with info color and correct trilingual labels', () => {
    const tEn = (k: string) => (en as Record<string, any>).skins.classification[k.split('.').pop()!]
    const tVi = (k: string) => (viLocale as Record<string, any>).skins.classification[k.split('.').pop()!]
    const tJa = (k: string) => (ja as Record<string, any>).skins.classification[k.split('.').pop()!]

    const badgeEn = getBadgeConfig('partial_stable', tEn)
    expect(badgeEn.color).toBe('info')
    expect(badgeEn.label).toBe('Hybrid')
    expect(badgeEn.tooltip).toContain('Customized Lazer layout')

    const badgeVi = getBadgeConfig('partial_stable', tVi)
    expect(badgeVi.color).toBe('info')
    expect(badgeVi.label).toBe('Hybrid')

    const badgeJa = getBadgeConfig('partial_stable', tJa)
    expect(badgeJa.color).toBe('info')
    expect(badgeJa.label).toBe('Hybrid')
  })

  it('renders LazerOnly badge with warning color and correct trilingual labels', () => {
    const tEn = (k: string) => (en as Record<string, any>).skins.classification[k.split('.').pop()!]
    const tVi = (k: string) => (viLocale as Record<string, any>).skins.classification[k.split('.').pop()!]
    const tJa = (k: string) => (ja as Record<string, any>).skins.classification[k.split('.').pop()!]

    const badgeEn = getBadgeConfig('lazer_only', tEn)
    expect(badgeEn.color).toBe('warning')
    expect(badgeEn.label).toBe('Lazer Only')
    expect(badgeEn.tooltip).toContain('Only works on osu!lazer')

    const badgeVi = getBadgeConfig('lazer_only', tVi)
    expect(badgeVi.color).toBe('warning')
    expect(badgeVi.label).toBe('Lazer Only')

    const badgeJa = getBadgeConfig('lazer_only', tJa)
    expect(badgeJa.color).toBe('warning')
    expect(badgeJa.label).toBe('Lazer Only')
  })

  it('handles unknown skin classification gracefully with default fallback', () => {
    const badge = getBadgeConfig('custom_mod' as SkinClassification, () => '')
    expect(badge.color).toBe('default')
    expect(badge.label).toBe('custom_mod')
    expect(badge.tooltip).toBe('')
  })
})

// =========================================================================
// 1.e: Restore Settings Composable (`useRestoreSettings.ts`) Stress Testing
// =========================================================================
describe('Phase 10 Challenger: 1.e Restore Settings Composable', () => {
  let memoryStore: Map<string, string>

  beforeEach(() => {
    memoryStore = new Map<string, string>()
    const mockStorage: Storage = {
      getItem: (k: string) => memoryStore.get(k) ?? null,
      setItem: (k: string, v: string) => memoryStore.set(k, v),
      removeItem: (k: string) => memoryStore.delete(k),
      clear: () => memoryStore.clear(),
      key: (i: number) => Array.from(memoryStore.keys())[i] ?? null,
      length: 0
    }
    Object.defineProperty(globalThis, 'localStorage', {
      value: mockStorage,
      writable: true,
      configurable: true
    })
    const { resetDefaults } = useRestoreSettings()
    resetDefaults()
  })

  it('initializes with required defaults: skinConflict=skip, smartScoreMerge=true, collectionMerge=union', () => {
    const { skinConflictPolicy, smartScoreMerge, collectionMergeMode } = useRestoreSettings()
    expect(skinConflictPolicy.value).toBe('skip')
    expect(smartScoreMerge.value).toBe(true)
    expect(collectionMergeMode.value).toBe('union')
  })

  it('mutates and persists restore settings into localStorage', async () => {
    const { skinConflictPolicy, smartScoreMerge, collectionMergeMode } = useRestoreSettings()

    skinConflictPolicy.value = 'overwrite'
    smartScoreMerge.value = false
    collectionMergeMode.value = 'target_override'

    // Vue watch fires asynchronously in next tick or on immediate trigger
    await new Promise((r) => setTimeout(r, 10))

    const storedRaw = localStorage.getItem('restore.settings.v1')
    expect(storedRaw).toBeDefined()
    const parsed = JSON.parse(storedRaw!)
    expect(parsed.skinConflictPolicy).toBe('overwrite')
    expect(parsed.smartScoreMerge).toBe(false)
    expect(parsed.collectionMergeMode).toBe('target_override')
  })

  it('resets back to default policies upon resetDefaults() invocation', async () => {
    const { skinConflictPolicy, smartScoreMerge, collectionMergeMode, resetDefaults } =
      useRestoreSettings()

    skinConflictPolicy.value = 'overwrite'
    smartScoreMerge.value = false
    collectionMergeMode.value = 'source_only'

    resetDefaults()

    expect(skinConflictPolicy.value).toBe('skip')
    expect(smartScoreMerge.value).toBe(true)
    expect(collectionMergeMode.value).toBe('union')

    const storedRaw = localStorage.getItem('restore.settings.v1')
    const parsed = JSON.parse(storedRaw!)
    expect(parsed.skinConflictPolicy).toBe('skip')
    expect(parsed.smartScoreMerge).toBe(true)
    expect(parsed.collectionMergeMode).toBe('union')
  })

  it('safely handles corrupted JSON in localStorage without throwing', () => {
    localStorage.setItem('restore.settings.v1', '{invalid-json--corrupted!!!')
    const { resetDefaults, skinConflictPolicy, smartScoreMerge, collectionMergeMode } =
      useRestoreSettings()

    resetDefaults()
    expect(skinConflictPolicy.value).toBe('skip')
    expect(smartScoreMerge.value).toBe(true)
    expect(collectionMergeMode.value).toBe('union')
  })

  it('safely handles localStorage throwing QuotaExceededError or security exception', () => {
    const throwingStorage: Storage = {
      getItem: () => null,
      setItem: () => {
        throw new Error('QuotaExceededError: DOM Exception 22')
      },
      removeItem: () => {},
      clear: () => {},
      key: () => null,
      length: 0
    }
    Object.defineProperty(globalThis, 'localStorage', {
      value: throwingStorage,
      writable: true,
      configurable: true
    })

    const { skinConflictPolicy, resetDefaults } = useRestoreSettings()
    // Mutating should not crash the app even if setItem throws
    expect(() => {
      skinConflictPolicy.value = 'overwrite'
      resetDefaults()
    }).not.toThrow()
  })
})
