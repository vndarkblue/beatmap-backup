import { ref, watch, type Ref } from 'vue'
import { DefaultBeatmapMirrors } from '@/config/beatmapMirrors'
import { FRONTEND_DEFAULTS, STORAGE_KEYS } from '@/config/frontendConstants'
import type { AppSettings } from '@/preload/electronApiTypes'

interface DownloadSettingsReturn {
  threadCount: Ref<number>
  selectedSources: Ref<string[]>
  removeFromStable: Ref<boolean>
  removeFromLazer: Ref<boolean>
  noVideo: Ref<boolean>
  waitForDownloadsOnPause: Ref<boolean>
  load: (backendSettings?: AppSettings) => void
}

export function useDownloadSettings(): DownloadSettingsReturn {
  const threadCount = ref<number>(FRONTEND_DEFAULTS.THREAD_COUNT)
  const selectedSources = ref<string[]>(DefaultBeatmapMirrors.map((s) => s.name))
  const removeFromStable = ref(false)
  const removeFromLazer = ref(false)
  const noVideo = ref(false)
  const waitForDownloadsOnPause = ref(true)

  let isLoading = false

  function saveLocalOnly(): void {
    try {
      localStorage.setItem(
        STORAGE_KEYS.DOWNLOAD_SETTINGS,
        JSON.stringify({
          threadCount: threadCount.value,
          selectedSources: selectedSources.value,
          removeFromStable: removeFromStable.value,
          removeFromLazer: removeFromLazer.value,
          noVideo: noVideo.value,
          waitForDownloadsOnPause: waitForDownloadsOnPause.value
        })
      )
    } catch {
      // ignore storage failure
    }
  }

  function save(): void {
    if (isLoading) return
    saveLocalOnly()
    if (typeof window !== 'undefined' && window.electronAPI?.settings?.update) {
      void window.electronAPI.settings
        .update({
          downloadThreadCount: threadCount.value,
          selectedMirrors: [...selectedSources.value],
          removeFromStable: removeFromStable.value,
          removeFromLazer: removeFromLazer.value,
          noVideo: noVideo.value,
          waitForDownloadsOnPause: waitForDownloadsOnPause.value
        })
        .catch(() => {})
    }
  }

  function load(backendSettings?: AppSettings): void {
    isLoading = true
    try {
      const raw = localStorage.getItem(STORAGE_KEYS.DOWNLOAD_SETTINGS)
      if (raw) {
        const s = JSON.parse(raw)
        threadCount.value = s.threadCount ?? FRONTEND_DEFAULTS.THREAD_COUNT
        selectedSources.value = s.selectedSources?.length
          ? s.selectedSources
          : DefaultBeatmapMirrors.map((src) => src.name)
        removeFromStable.value = s.removeFromStable ?? false
        removeFromLazer.value = s.removeFromLazer ?? false
        noVideo.value = s.noVideo ?? false
        waitForDownloadsOnPause.value = s.waitForDownloadsOnPause ?? true
      } else {
        threadCount.value = FRONTEND_DEFAULTS.THREAD_COUNT
        selectedSources.value = DefaultBeatmapMirrors.map((src) => src.name)
        removeFromStable.value = false
        removeFromLazer.value = false
        noVideo.value = false
        waitForDownloadsOnPause.value = true
      }

      // Authoritative backend settings from settings.json (critical for Portable mode)
      if (backendSettings) {
        if (typeof backendSettings.downloadThreadCount === 'number') {
          threadCount.value = backendSettings.downloadThreadCount
        }
        if (Array.isArray(backendSettings.selectedMirrors) && backendSettings.selectedMirrors.length > 0) {
          selectedSources.value = backendSettings.selectedMirrors
        }
        if (typeof backendSettings.removeFromStable === 'boolean') {
          removeFromStable.value = backendSettings.removeFromStable
        }
        if (typeof backendSettings.removeFromLazer === 'boolean') {
          removeFromLazer.value = backendSettings.removeFromLazer
        }
        if (typeof backendSettings.noVideo === 'boolean') {
          noVideo.value = backendSettings.noVideo
        }
        if (typeof backendSettings.waitForDownloadsOnPause === 'boolean') {
          waitForDownloadsOnPause.value = backendSettings.waitForDownloadsOnPause
        }
        saveLocalOnly()
      }
    } catch {
      // Ignore malformed saved data
    } finally {
      isLoading = false
    }
  }

  watch(
    [
      threadCount,
      selectedSources,
      removeFromStable,
      removeFromLazer,
      noVideo,
      waitForDownloadsOnPause
    ],
    save,
    { flush: 'sync' }
  )

  return {
    threadCount,
    selectedSources,
    removeFromStable,
    removeFromLazer,
    noVideo,
    waitForDownloadsOnPause,
    load
  }
}
