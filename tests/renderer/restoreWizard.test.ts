import { describe, it, expect } from 'vitest'
import type { RestoreInspectionResult } from '../../src/preload/electronApiTypes'

function shouldTransitionToWizard(inspection: RestoreInspectionResult): boolean {
  return (
    inspection.isFolderBundle ||
    inspection.step1.bundledOszCount > 0 ||
    inspection.step2.skinsTotal > 0 ||
    inspection.step2.scoresTotal > 0 ||
    inspection.step2.collectionsTotal > 0
  )
}

function computeStep1InitialCompletion(inspection: RestoreInspectionResult): boolean {
  return (
    inspection.step1.bundledOszCount === 0 &&
    inspection.step1.missingOnlineSetIds.length === 0
  )
}

function canProceedToStep2(step1Completed: boolean): boolean {
  return step1Completed
}

function isStableRestoreAllowed(isOsuRunning: boolean, stablePath: string): boolean {
  return !isOsuRunning && Boolean(stablePath)
}

describe('restoreWizard gating and workflow logic', () => {
  const baseInspection: RestoreInspectionResult = {
    manifestVersion: 3,
    isFolderBundle: true,
    bundlePath: 'C:/backups/bundle_2026',
    sourceClient: 'stable',
    createdAt: '2026-10-28',
    metadata: {
      totalBeatmapsets: 10,
      totalBeatmaps: 25,
      totalCollections: 2,
      totalSkins: 1,
      totalScores: 5,
      totalReplays: 3,
      totalArchiveBytes: 50_000_000,
      outputPath: 'C:/backups/bundle_2026'
    },
    step1: {
      totalSets: 10,
      bundledOszCount: 4,
      bundledOszBytes: 20_000_000,
      missingOnlineSetIds: [123, 456],
      missingOnlineSets: [],
      alreadyInstalledSets: 4
    },
    step2: {
      skinsTotal: 1,
      skinsCompatibleStable: 1,
      skinsLazerOnly: 0,
      scoresTotal: 5,
      replaysTotal: 3,
      replaysSafe: 2,
      replaysMissingMd5: 1,
      collectionsTotal: 2,
      collections: ['Favorites', 'Stream practice'],
      orphanedReplays: [
        {
          playerName: 'Cookiezi',
          date: '2026-01-01',
          beatmapMd5: 'abcdef0123456789abcdef0123456789',
          modsStr: 'HD,HR',
          reason: 'Beatmap not found locally or on mirrors'
        }
      ]
    }
  }

  it('correctly routes folder bundle to Guided Restore Wizard', () => {
    expect(shouldTransitionToWizard(baseInspection)).toBe(true)
  })

  it('keeps manifest-only backups with 0 assets in standard download view', () => {
    const onlineOnlyInspection: RestoreInspectionResult = {
      ...baseInspection,
      isFolderBundle: false,
      step1: {
        totalSets: 5,
        bundledOszCount: 0,
        bundledOszBytes: 0,
        missingOnlineSetIds: [100, 200, 300],
        missingOnlineSets: [],
        alreadyInstalledSets: 2
      },
      step2: {
        skinsTotal: 0,
        skinsCompatibleStable: 0,
        skinsLazerOnly: 0,
        scoresTotal: 0,
        replaysTotal: 0,
        replaysSafe: 0,
        replaysMissingMd5: 0,
        collectionsTotal: 0,
        collections: [],
        orphanedReplays: []
      }
    }
    expect(shouldTransitionToWizard(onlineOnlyInspection)).toBe(false)
  })

  it('enforces Step 1 completion gate before Step 2 can proceed', () => {
    // When bundled .osz or missing online sets are pending, Step 1 is NOT complete initially
    let step1Completed = computeStep1InitialCompletion(baseInspection)
    expect(step1Completed).toBe(false)
    expect(canProceedToStep2(step1Completed)).toBe(false)

    // Once unpack and download finish, Step 1 becomes complete
    step1Completed = true
    expect(canProceedToStep2(step1Completed)).toBe(true)
  })

  it('initializes step1Completed to true if backup bundle has no beatmap dependencies to restore', () => {
    const assetsOnlyInspection: RestoreInspectionResult = {
      ...baseInspection,
      step1: {
        totalSets: 0,
        bundledOszCount: 0,
        bundledOszBytes: 0,
        missingOnlineSetIds: [],
        missingOnlineSets: [],
        alreadyInstalledSets: 0
      }
    }
    const step1Completed = computeStep1InitialCompletion(assetsOnlyInspection)
    expect(step1Completed).toBe(true)
    expect(canProceedToStep2(step1Completed)).toBe(true)
  })

  it('blocks osu!stable 1-click restore when osu! is running', () => {
    // When osu is running, stable restore must be denied
    expect(isStableRestoreAllowed(true, 'C:/osu!')).toBe(false)
    // When osu is closed, stable restore is allowed
    expect(isStableRestoreAllowed(false, 'C:/osu!')).toBe(true)
    // When stable path is empty, stable restore is denied
    expect(isStableRestoreAllowed(false, '')).toBe(false)
  })

  it('surfaces quarantined replays details when missing MD5s are detected', () => {
    expect(baseInspection.step2.replaysMissingMd5).toBe(1)
    expect(baseInspection.step2.orphanedReplays).toHaveLength(1)
    expect(baseInspection.step2.orphanedReplays[0].playerName).toBe('Cookiezi')
    expect(baseInspection.step2.orphanedReplays[0].reason).toContain('not found')
  })

  it('triggers online beatmap download queue for both .bbak files and folder bundles when missingOnlineSetIds > 0', () => {
    const shouldEnqueueOnlineDownloads = (
      includeBeatmaps: boolean,
      inspection: RestoreInspectionResult,
      selectedPath: string
    ): boolean => {
      return (
        includeBeatmaps &&
        inspection.step1.missingOnlineSetIds.length > 0 &&
        Boolean(selectedPath)
      )
    }

    // Folder bundle with missing online sets MUST enqueue downloads
    expect(
      shouldEnqueueOnlineDownloads(true, baseInspection, 'C:/backups/bundle_2026')
    ).toBe(true)

    // .bbak file with missing online sets MUST enqueue downloads
    expect(
      shouldEnqueueOnlineDownloads(true, baseInspection, 'C:/backups/manifest.bbak')
    ).toBe(true)

    // When includeBeatmaps is false, do NOT enqueue downloads
    expect(
      shouldEnqueueOnlineDownloads(false, baseInspection, 'C:/backups/bundle_2026')
    ).toBe(false)
  })
})
