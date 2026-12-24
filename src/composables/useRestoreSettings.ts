import { ref, computed, watch } from 'vue'
import type { SkinConflictPolicy, CollectionMergeMode } from '@/bindings/tauri'
import type { AppSettings } from '@/preload/electronApiTypes'

const RESTORE_SETTINGS_KEY = 'restore.settings.v1'

export interface RestoreSettings {
  skinConflictPolicy: SkinConflictPolicy
  smartScoreMerge: boolean
  collectionMergeMode: CollectionMergeMode
}

const defaultRestoreSettings: RestoreSettings = {
  skinConflictPolicy: 'skip',
  smartScoreMerge: true,
  collectionMergeMode: 'union'
}

function getStorage(): Storage | null {
  try {
    if (typeof localStorage !== 'undefined') return localStorage
  } catch {
    // ignore
  }
  return null
}

function loadSavedSettings(): RestoreSettings {
  try {
    const storage = getStorage()
    const raw = storage ? storage.getItem(RESTORE_SETTINGS_KEY) : null
    if (!raw) return { ...defaultRestoreSettings }
    const parsed = JSON.parse(raw) as Partial<RestoreSettings>
    return {
      skinConflictPolicy: parsed.skinConflictPolicy ?? defaultRestoreSettings.skinConflictPolicy,
      smartScoreMerge: parsed.smartScoreMerge ?? defaultRestoreSettings.smartScoreMerge,
      collectionMergeMode: parsed.collectionMergeMode ?? defaultRestoreSettings.collectionMergeMode
    }
  } catch {
    return { ...defaultRestoreSettings }
  }
}

const skinConflictPolicy = ref<SkinConflictPolicy>(loadSavedSettings().skinConflictPolicy)
const smartScoreMerge = ref<boolean>(loadSavedSettings().smartScoreMerge)
const collectionMergeMode = ref<CollectionMergeMode>(loadSavedSettings().collectionMergeMode)
let suppressBackendSync = false

function persistLocalOnly(): void {
  try {
    const storage = getStorage()
    if (storage) {
      storage.setItem(
        RESTORE_SETTINGS_KEY,
        JSON.stringify({
          skinConflictPolicy: skinConflictPolicy.value,
          smartScoreMerge: smartScoreMerge.value,
          collectionMergeMode: collectionMergeMode.value
        })
      )
    }
  } catch (e) {
    console.warn('Failed to save restore settings to localStorage:', e)
  }
}

function persistSettings(): void {
  persistLocalOnly()
  if (
    !suppressBackendSync &&
    typeof window !== 'undefined' &&
    window.electronAPI?.settings?.update
  ) {
    void window.electronAPI.settings
      .update({
        skinConflictPolicy: skinConflictPolicy.value,
        smartScoreMerge: smartScoreMerge.value,
        collectionMergeMode: collectionMergeMode.value
      })
      .catch(() => {})
  }
}

watch([skinConflictPolicy, smartScoreMerge, collectionMergeMode], persistSettings)

export function useRestoreSettings() {
  const isRestoreDefault = computed(() => {
    return (
      skinConflictPolicy.value === defaultRestoreSettings.skinConflictPolicy &&
      smartScoreMerge.value === defaultRestoreSettings.smartScoreMerge &&
      collectionMergeMode.value === defaultRestoreSettings.collectionMergeMode
    )
  })

  const syncFromBackend = (
    backend: Pick<
      AppSettings,
      'skinConflictPolicy' | 'smartScoreMerge' | 'collectionMergeMode'
    >
  ): void => {
    suppressBackendSync = true
    try {
      if (backend.skinConflictPolicy !== undefined) {
        skinConflictPolicy.value = backend.skinConflictPolicy
      }
      if (backend.smartScoreMerge !== undefined) {
        smartScoreMerge.value = backend.smartScoreMerge
      }
      if (backend.collectionMergeMode !== undefined) {
        collectionMergeMode.value = backend.collectionMergeMode
      }
      persistLocalOnly()
    } finally {
      suppressBackendSync = false
    }
  }

  const resetDefaults = (): void => {
    skinConflictPolicy.value = defaultRestoreSettings.skinConflictPolicy
    smartScoreMerge.value = defaultRestoreSettings.smartScoreMerge
    collectionMergeMode.value = defaultRestoreSettings.collectionMergeMode
    persistSettings()
  }

  return {
    skinConflictPolicy,
    smartScoreMerge,
    collectionMergeMode,
    isRestoreDefault,
    syncFromBackend,
    resetDefaults
  }
}
