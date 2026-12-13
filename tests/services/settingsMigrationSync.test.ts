import { nextTick } from 'vue'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { STORAGE_KEYS } from '../../src/config/frontendConstants'

const backingMap = new Map<string, unknown>()

vi.mock('electron', () => ({
  safeStorage: {
    isEncryptionAvailable: () => false,
    encryptString: (v: string) => Buffer.from(v, 'utf8'),
    decryptString: (b: Buffer) => b.toString('utf8')
  }
}))

vi.mock('electron-store', () => {
  return {
    default: class MockStore {
      private defaults: Record<string, unknown>

      constructor(opts?: { defaults?: Record<string, unknown> }) {
        this.defaults = { ...(opts?.defaults ?? {}) }
      }

      get(key: string, fallback?: unknown): unknown {
        if (backingMap.has(key)) {
          return backingMap.get(key)
        }
        if (key in this.defaults && this.defaults[key] !== undefined) {
          return this.defaults[key]
        }
        return fallback
      }

      set(key: string, value: unknown): void {
        backingMap.set(key, value)
      }

      clear(): void {
        backingMap.clear()
      }
    }
  }
})

function createMemoryStorage(): Storage {
  const store = new Map<string, string>()
  return {
    get length() {
      return store.size
    },
    clear: () => store.clear(),
    getItem: (key: string) => (store.has(key) ? store.get(key)! : null),
    key: (index: number) => Array.from(store.keys())[index] ?? null,
    removeItem: (key: string) => {
      store.delete(key)
    },
    setItem: (key: string, value: string) => {
      store.set(key, String(value))
    }
  }
}

describe('Settings migration sync readiness (Electron v1.3.2 -> osu!backup Rust v2.0.0)', () => {
  const originalWindow = (globalThis as Record<string, unknown>).window
  const originalLocalStorage = (globalThis as Record<string, unknown>).localStorage

  beforeEach(() => {
    backingMap.clear()
    vi.clearAllMocks()
    ;(globalThis as Record<string, unknown>).localStorage = createMemoryStorage()
  })

  afterEach(() => {
    ;(globalThis as Record<string, unknown>).window = originalWindow
    ;(globalThis as Record<string, unknown>).localStorage = originalLocalStorage
  })

  // TC-20: settingsStore schema defaults and persistence for migration-ready fields
  it('TC-20: provides deterministic migration defaults on legacy settings.json and persists theme/locale/download flags', async () => {
    const { getSettings, updateSettings } = await import('../../src/services/settingsStore')

    const initial = getSettings()
    expect(initial.theme).toBe('light')
    expect(initial.locale).toBe('en')
    expect(initial.noVideo).toBe(false)
    expect(initial.removeFromStable).toBe(false)
    expect(initial.removeFromLazer).toBe(false)

    updateSettings({
      theme: 'dark',
      locale: 'vi',
      noVideo: true,
      removeFromStable: true,
      removeFromLazer: false
    })

    const updated = getSettings()
    expect(updated.theme).toBe('dark')
    expect(updated.locale).toBe('vi')
    expect(updated.noVideo).toBe(true)
    expect(updated.removeFromStable).toBe(true)
    expect(updated.removeFromLazer).toBe(false)
  })

  // TC-21: useDownloadSettings mirrors localStorage preferences into settings.json via electronAPI
  it('TC-21: syncs download preferences from localStorage to window.electronAPI.settings.update on load and mutation', async () => {
    const mockSettingsUpdate = vi.fn().mockResolvedValue({ success: true })
    ;(globalThis as Record<string, unknown>).window = {
      electronAPI: {
        settings: {
          update: mockSettingsUpdate
        }
      }
    }

    localStorage.setItem(
      STORAGE_KEYS.DOWNLOAD_SETTINGS,
      JSON.stringify({
        threadCount: 4,
        selectedSources: ['Nekoha', 'catboy.best'],
        removeFromStable: true,
        removeFromLazer: false,
        noVideo: false,
        waitForDownloadsOnPause: true
      })
    )

    const { useDownloadSettings } = await import(
      '../../src/renderer/src/composables/useDownloadSettings'
    )
    const dlSettings = useDownloadSettings()
    dlSettings.load()
    await nextTick()

    expect(mockSettingsUpdate).toHaveBeenCalledWith(
      expect.objectContaining({
        downloadThreadCount: 4,
        selectedMirrors: ['Nekoha', 'catboy.best'],
        removeFromStable: true,
        removeFromLazer: false,
        noVideo: false,
        waitForDownloadsOnPause: true
      })
    )

    mockSettingsUpdate.mockClear()
    dlSettings.noVideo.value = true
    dlSettings.removeFromLazer.value = true
    await nextTick()

    expect(mockSettingsUpdate).toHaveBeenCalledWith(
      expect.objectContaining({
        noVideo: true,
        removeFromLazer: true
      })
    )
  })

  // TC-22: Graceful fallback when window.electronAPI is absent
  it('TC-22: operates without throwing when window.electronAPI is undefined', async () => {
    ;(globalThis as Record<string, unknown>).window = {}

    const { useDownloadSettings } = await import(
      '../../src/renderer/src/composables/useDownloadSettings'
    )
    const dlSettings = useDownloadSettings()

    expect(() => dlSettings.load()).not.toThrow()
    dlSettings.noVideo.value = true
    await nextTick()

    const saved = JSON.parse(localStorage.getItem(STORAGE_KEYS.DOWNLOAD_SETTINGS) ?? '{}')
    expect(saved.noVideo).toBe(true)
  })
})
