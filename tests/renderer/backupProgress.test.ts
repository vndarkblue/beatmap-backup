import { describe, it, expect } from 'vitest'
import en from '../../src/i18n/locales/en.json'
import vi from '../../src/i18n/locales/vi.json'
import ja from '../../src/i18n/locales/ja.json'

describe('Backup Progress Contract & Consistency', () => {
  describe('i18n Parity for Progress & Cancellation Strings', () => {
    it('verifies cancelExport string in all locales', () => {
      expect(en.backup.skins.cancelExport).toBe('Cancel Backup')
      expect(vi.backup.skins.cancelExport).toBe('Hủy sao lưu')
      expect(ja.backup.skins.cancelExport).toBe('バックアップをキャンセル')
    })

    it('verifies localProgress template string in all locales with required placeholders', () => {
      const locales = [en, vi, ja]
      for (const loc of locales) {
        expect(loc.backup.localProgress).toContain('{current}')
        expect(loc.backup.localProgress).toContain('{total}')
        expect(loc.backup.localProgress).toContain('{percent}')
      }
    })

    it('verifies exportingProgress for skins in all locales', () => {
      const locales = [en, vi, ja]
      for (const loc of locales) {
        expect(loc.backup.skins.exportingProgress).toContain('{current}')
        expect(loc.backup.skins.exportingProgress).toContain('{total}')
      }
    })

    it('verifies generic export status text in all locales', () => {
      expect(en.backup.exporting).toBeDefined()
      expect(vi.backup.exporting).toBeDefined()
      expect(ja.backup.exporting).toBeDefined()
    })

    it('verifies restore inspection progress strings with placeholder parity in all locales', () => {
      const locales = [en, vi, ja]
      for (const loc of locales) {
        expect(loc.restore.inspecting).toBeDefined()
        expect(loc.restore.inspectingManifest).toBeDefined()
        expect(loc.restore.inspectingInstalled).toContain('{current}')
        expect(loc.restore.inspectingInstalled).toContain('{total}')
        expect(loc.restore.inspectingOsz).toContain('{current}')
        expect(loc.restore.inspectingOsz).toContain('{total}')
        expect(loc.restore.inspectingReplays).toBeDefined()
      }
    })
  })

  describe('Progress State Evaluation Logic', () => {
    interface ProgressCardState {
      active: boolean
      stageText: string
      percent?: number
      indeterminate: boolean
      detailText: string
      canCancel: boolean
    }

    function computeUnifiedProgress(
      isLiteMode: boolean,
      isExporting: boolean,
      unifiedProgressPercent: number,
      stageText: string,
      itemDetail: string
    ): ProgressCardState {
      return {
        active: isExporting,
        stageText: stageText || 'Exporting backup...',
        percent: isLiteMode ? undefined : unifiedProgressPercent,
        indeterminate: isLiteMode || (!isLiteMode && unifiedProgressPercent === 0),
        detailText: isLiteMode ? 'Lightweight .bbak file' : itemDetail,
        canCancel: !isLiteMode
      }
    }

    function computeCollectionProgress(
      isExporting: boolean,
      backupLocalBeatmaps: boolean,
      localProgress: { current: number; total: number; percent: number; currentBeatmap?: string }
    ): ProgressCardState {
      const isDeterminate = backupLocalBeatmaps && localProgress.total > 0
      return {
        active: isExporting,
        stageText: isDeterminate
          ? `Backing up offline beatmaps: ${localProgress.current}/${localProgress.total}`
          : 'Exporting collections...',
        percent: isDeterminate ? localProgress.percent : undefined,
        indeterminate: !isDeterminate,
        detailText: backupLocalBeatmaps ? (localProgress.currentBeatmap || '') : 'Collections metadata',
        canCancel: false
      }
    }

    it('handles Unified Bundle mode with active determinate progress', () => {
      const state = computeUnifiedProgress(false, true, 42, 'BEATMAPS: 42/100', '12345 Artist - Title.osz')
      expect(state.active).toBe(true)
      expect(state.percent).toBe(42)
      expect(state.indeterminate).toBe(false)
      expect(state.canCancel).toBe(true)
      expect(state.detailText).toBe('12345 Artist - Title.osz')
    })

    it('handles Unified Manifest mode with indeterminate animation and no cancellation', () => {
      const state = computeUnifiedProgress(true, true, 0, 'Exporting backup...', '')
      expect(state.active).toBe(true)
      expect(state.percent).toBeUndefined()
      expect(state.indeterminate).toBe(true)
      expect(state.canCancel).toBe(false)
    })

    it('handles Collection manifest export with indeterminate progress bar', () => {
      const state = computeCollectionProgress(true, false, { current: 0, total: 0, percent: 0 })
      expect(state.active).toBe(true)
      expect(state.percent).toBeUndefined()
      expect(state.indeterminate).toBe(true)
      expect(state.stageText).toBe('Exporting collections...')
    })

    it('handles Collection local beatmaps (.osz) with determinate progress', () => {
      const state = computeCollectionProgress(true, true, {
        current: 5,
        total: 10,
        percent: 50,
        currentBeatmap: 'BeatmapSet #101'
      })
      expect(state.active).toBe(true)
      expect(state.percent).toBe(50)
      expect(state.indeterminate).toBe(false)
      expect(state.stageText).toContain('5/10')
      expect(state.detailText).toBe('BeatmapSet #101')
    })

    it('evaluates restore inspection progress from payload', () => {
      // Manifest reading phase
      const manifestState = {
        active: true,
        percent: undefined,
        indeterminate: true,
        stageText: en.restore.inspectingManifest
      }
      expect(manifestState.indeterminate).toBe(true)
      expect(manifestState.percent).toBeUndefined()

      // Songs scanning phase
      const current = 1200
      const total = 4000
      const scanPercent = Math.min(100, Math.round((current / total) * 100))
      expect(scanPercent).toBe(30)
      const scanText = en.restore.inspectingInstalled
        .replace('{current}', current.toLocaleString())
        .replace('{total}', total.toLocaleString())
      expect(scanText).toContain(current.toLocaleString())
      expect(scanText).toContain(total.toLocaleString())
    })
  })
})

