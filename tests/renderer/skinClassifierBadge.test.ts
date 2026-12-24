import { describe, it, expect } from 'vitest'
import type { SkinClassification } from '../../src/bindings/tauri'
import en from '../../src/i18n/locales/en.json'
import vi from '../../src/i18n/locales/vi.json'
import ja from '../../src/i18n/locales/ja.json'

interface BadgeConfig {
  color: string
  labelKey: string
  tooltipKey: string
}

function getBadgeConfig(classification: SkinClassification): BadgeConfig {
  switch (classification) {
    case 'universal':
      return {
        color: 'success',
        labelKey: 'skins.classification.universal',
        tooltipKey: 'skins.classification.universalTooltip'
      }
    case 'partial_stable':
      return {
        color: 'info',
        labelKey: 'skins.classification.partial_stable',
        tooltipKey: 'skins.classification.partialStableTooltip'
      }
    case 'lazer_only':
      return {
        color: 'warning',
        labelKey: 'skins.classification.lazer_only',
        tooltipKey: 'skins.classification.lazerOnlyTooltip'
      }
  }
}

describe('skinClassifierBadge configuration', () => {
  it('maps universal skin classification to success color and correct i18n keys', () => {
    const config = getBadgeConfig('universal')
    expect(config.color).toBe('success')
    expect(config.labelKey).toBe('skins.classification.universal')
    expect(config.tooltipKey).toBe('skins.classification.universalTooltip')

    expect(en.skins.classification.universal).toBe('Universal')
    expect(vi.skins.classification.universal).toBe('Universal')
    expect(ja.skins.classification.universal).toBe('Universal')
  })

  it('maps partial_stable skin classification to info color and correct i18n keys', () => {
    const config = getBadgeConfig('partial_stable')
    expect(config.color).toBe('info')
    expect(config.labelKey).toBe('skins.classification.partial_stable')
    expect(config.tooltipKey).toBe('skins.classification.partialStableTooltip')

    expect(en.skins.classification.partial_stable).toBe('Hybrid')
    expect(vi.skins.classification.partial_stable).toBe('Hybrid')
    expect(ja.skins.classification.partial_stable).toBe('Hybrid')
  })

  it('maps lazer_only skin classification to warning color and correct i18n keys', () => {
    const config = getBadgeConfig('lazer_only')
    expect(config.color).toBe('warning')
    expect(config.labelKey).toBe('skins.classification.lazer_only')
    expect(config.tooltipKey).toBe('skins.classification.lazerOnlyTooltip')

    expect(en.skins.classification.lazer_only).toBe('Lazer Only')
    expect(vi.skins.classification.lazer_only).toBe('Lazer Only')
    expect(ja.skins.classification.lazer_only).toBe('Lazer Only')
  })
})
