<template>
  <div class="w-full" :lang="currentLocale">
    <div class="beatmaps-grid-layout">
      <!-- Left Column: Filter Criteria & Backup Scope Configuration -->
      <div class="flex w-full flex-col gap-5">
        <!-- 1. Filter Criteria Island -->
        <AppIsland
          icon="$filterVariant"
          :title="$t('filter.criteriaTitle')"
          card-class="filter-criteria-island"
          content-class="px-4 sm:px-6 pb-4"
        >
          <template #header-extra>
            <UiTooltip :text="$t('filter.resetAll')" side="left">
              <UiButton
                variant="ghost"
                size="xs"
                icon-only
                icon="$restore"
                :lang="currentLocale"
                :disabled="isFilterDefault || isLoading"
                :aria-label="$t('filter.resetAll')"
                @click="resetFilters"
              />
            </UiTooltip>
          </template>

          <FilterCriteriaCard
            ref="criteriaCardRef"
            v-model:selected-modes="selectedModes"
            v-model:selected-status="selectedStatus"
            v-model:general-search="generalSearch"
            v-model:length-range="lengthRange"
            v-model:mode-stats="modeStats"
          />
        </AppIsland>

        <!-- 2. Backup Sources & Scope Options Island -->
        <AppIsland
          icon="$cogOutline"
          :title="$t('backup.beatmaps.title')"
          card-class="backup-options-island"
          content-class="px-4 sm:px-6 pb-5"
        >
          <!-- Section 1: Sources -->
          <div class="mb-4">
            <h3 class="mb-2.5 text-sm font-semibold text-ink" :lang="currentLocale">
              {{ $t('backup.sources.title') }}
            </h3>
            <div class="grid grid-cols-2 gap-2.5 pl-1">
              <UiClientToggle
                v-model="stableBackup"
                client="stable"
                :disabled="!isStablePathValid"
                :subtitle="!isStablePathValid ? $t('settings.database.notConfigured') : undefined"
                :label="$t('settings.database.stable')"
              />
              <UiClientToggle
                v-model="lazerBackup"
                client="lazer"
                :disabled="!isLazerPathValid"
                :subtitle="!isLazerPathValid ? $t('settings.database.notConfigured') : undefined"
                :label="$t('settings.database.lazer')"
              />
            </div>
          </div>

          <div class="my-4 h-px bg-border-subtle" />

          <!-- Section 2: Content Types -->
          <div class="mb-4">
            <h3 class="mb-2.5 text-sm font-semibold text-ink" :lang="currentLocale">
              {{ $t('backup.content.title') }}
            </h3>
            <div class="space-y-2.5 pl-1">
              <div class="flex items-center gap-1.5">
                <UiSwitch
                  v-model="backupOnlineIds"
                  :label="$t('backup.content.onlineIds')"
                  size="sm"
                />
                <UiTooltip :text="$t('backup.content.onlineIdsPending')" side="top">
                  <button
                    type="button"
                    :aria-label="$t('backup.content.onlineIdsPending')"
                    class="inline-flex h-5 w-5 cursor-help items-center justify-center rounded-full text-ink-muted transition-colors hover:bg-panel-hover hover:text-ink focus-visible:outline-2 focus-visible:outline-accent-pink"
                  >
                    <AppIcon icon="$helpCircleOutline" :size="15" />
                  </button>
                </UiTooltip>
              </div>

              <div class="flex items-center gap-1.5">
                <UiSwitch
                  v-model="backupLocalBeatmaps"
                  :label="$t('backup.content.localBeatmaps')"
                  size="sm"
                />
                <UiTooltip :text="$t('backup.content.localBeatmapsPending')" side="top">
                  <button
                    type="button"
                    :aria-label="$t('backup.content.localBeatmapsPending')"
                    class="inline-flex h-5 w-5 cursor-help items-center justify-center rounded-full text-ink-muted transition-colors hover:bg-panel-hover hover:text-ink focus-visible:outline-2 focus-visible:outline-accent-pink"
                  >
                    <AppIcon icon="$helpCircleOutline" :size="15" />
                  </button>
                </UiTooltip>
              </div>
            </div>
          </div>

          <div class="my-4 h-px bg-border-subtle" />

          <!-- Section 3: Replays & Scores Integration (Chốt chặn 1) -->
          <div>
            <h3 class="mb-2.5 text-sm font-semibold text-ink" :lang="currentLocale">
              {{ $t('backup.replays.toggle') }}
            </h3>
            <div class="space-y-2 pl-1">
              <UiSwitch
                v-model="backupSelectedMapReplays"
                :label="$t('backup.replays.toggle')"
                :description="$t('backup.replays.toggleHelp')"
                size="sm"
              />

              <div v-if="backupSelectedMapReplays" class="mt-3 space-y-2.5">
                <!-- Chốt chặn 1 Pinning Banner -->
                <DependencyPinningBanner :count="pinnedCustomCount" class="mb-2" />

                <!-- Sub-toggle: Orphaned & Exported Replays -->
                <UiSwitch
                  v-model="includeOrphanedAndExportedReplays"
                  :label="$t('backup.replays.orphanedToggle')"
                  :description="$t('backup.replays.orphanedToggleHelp')"
                  size="sm"
                />
              </div>
            </div>
          </div>
        </AppIsland>
      </div>

      <!-- Right Column: Filter Results Table -->
      <div class="w-full min-w-0">
        <AppIsland
          :title="$t('filter.results.title')"
          icon="$fileSearch"
          card-class="filter-results-island"
          content-class="px-4 sm:px-6 pb-5"
        >
          <FilterResultsCard
            v-model:page="page"
            v-model:page-size="pageSize"
            :rows="rows"
            :beatmap-count="beatmapCount"
            :beatmapset-count="beatmapsetCount"
            :duration-ms="durationMs"
            :is-loading="isLoading"
            :is-exporting="isExporting"
            :export-percent="exportPercent"
            :export-stage-text="exportStageText"
            :export-item-name="exportItemName"
            :can-cancel="isBundleExport"
            :is-cancelling="isCancelling"
            :sort-by="sortBy"
            :sort-order="sortOrder"
            @export="handleExport"
            @cancel-export="cancelExport"
            @toggle-sort="handleToggleSort"
          />
        </AppIsland>
      </div>
    </div>

    <!-- Notification Toast -->
    <UiToast
      v-model:open="showSnackbar"
      :variant="snackbarColor === 'error' ? 'danger' : 'success'"
      :timeout="4000"
      :message="snackbarText"
      :action-label="lastExportedPath ? $t('backup.unified.openFolder') : $t('notifications.actions.dismiss')"
      @action="lastExportedPath ? openExportedPath() : (showSnackbar = false)"
    />
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import AppIsland from '../common/AppIsland.vue'
import DependencyPinningBanner from './DependencyPinningBanner.vue'
import FilterCriteriaCard from '../filter/FilterCriteriaCard.vue'
import FilterResultsCard from '../filter/FilterResultsCard.vue'
import { AppIcon, UiButton, UiClientToggle, UiSwitch, UiToast, UiTooltip } from '@/components/ui'
import { type StatRanges, defaultModeStats, type FilterRow } from '../filter/types'
import type {
  ClientSourceType,
  UnifiedBackupRequest_Deserialize as UnifiedBackupRequest
} from '@/bindings/tauri'

const props = withDefaults(
  defineProps<{
    currentLocale: string
    isStablePathValid?: boolean
  isLazerPathValid?: boolean
  modelValueStable: boolean
    modelValueLazer: boolean
    modelValueOnlineIds: boolean
    modelValueLocalBeatmaps: boolean
    modelValueBackupSelectedMapReplays: boolean
    modelValueIncludeOrphanedAndExportedReplays: boolean
    pinnedCustomCount?: number
  }>(),
  {
    isStablePathValid: true,
    isLazerPathValid: true,
    pinnedCustomCount: 0
  }
)

const emit = defineEmits<{
  (e: 'update:modelValueStable', val: boolean): void
  (e: 'update:modelValueLazer', val: boolean): void
  (e: 'update:modelValueOnlineIds', val: boolean): void
  (e: 'update:modelValueLocalBeatmaps', val: boolean): void
  (e: 'update:modelValueBackupSelectedMapReplays', val: boolean): void
  (e: 'update:modelValueIncludeOrphanedAndExportedReplays', val: boolean): void
}>()

const { t } = useI18n()

// Props Computed Two-Way Binding
const stableBackup = computed({
  get: () => props.modelValueStable,
  set: (val) => emit('update:modelValueStable', val)
})

const lazerBackup = computed({
  get: () => props.modelValueLazer,
  set: (val) => emit('update:modelValueLazer', val)
})

const backupOnlineIds = computed({
  get: () => props.modelValueOnlineIds,
  set: (val) => emit('update:modelValueOnlineIds', val)
})

const backupLocalBeatmaps = computed({
  get: () => props.modelValueLocalBeatmaps,
  set: (val) => emit('update:modelValueLocalBeatmaps', val)
})

const backupSelectedMapReplays = computed({
  get: () => props.modelValueBackupSelectedMapReplays,
  set: (val) => emit('update:modelValueBackupSelectedMapReplays', val)
})

const includeOrphanedAndExportedReplays = computed({
  get: () => props.modelValueIncludeOrphanedAndExportedReplays,
  set: (val) => emit('update:modelValueIncludeOrphanedAndExportedReplays', val)
})

// Filter Parameters State
const selectedModes = ref<string[]>(['osu'])
const selectedStatus = ref<string>('any')
const generalSearch = ref<string>('')
const lengthRange = ref<[number, number]>([0, 1800])
const modeStats = ref<Record<string, StatRanges>>(defaultModeStats())
const sortBy = ref<string>('title')
const sortOrder = ref<'asc' | 'desc'>('asc')
const isExplicitlySorted = ref(false)

const criteriaCardRef = ref<InstanceType<typeof FilterCriteriaCard> | null>(null)

const page = ref(1)
const pageSize = ref(25)

// Results State
const rows = ref<FilterRow[]>([])
const beatmapCount = ref(0)
const beatmapsetCount = ref(0)
const durationMs = ref(0)
const isLoading = ref(false)
const isExporting = ref(false)
const exportPercent = ref<number | undefined>(undefined)
const exportStageText = ref('')
const exportItemName = ref('')
const isCancelling = ref(false)
const isBundleExport = computed(() =>
  Boolean(backupLocalBeatmaps.value || backupSelectedMapReplays.value)
)

// Notifications & Export State
const showSnackbar = ref(false)
const snackbarText = ref('')
const snackbarColor = ref('success')
const lastExportedPath = ref('')

let debounceTimer: ReturnType<typeof setTimeout> | undefined
let isResettingPage = false
let activeQueryId = 0

const isFilterDefault = computed(() => {
  const modesDefault = selectedModes.value.length === 1 && selectedModes.value[0] === 'osu'
  const statusDefault = selectedStatus.value === 'any'
  const searchDefault = (generalSearch.value || '').trim() === ''
  const lengthDefault = lengthRange.value[0] === 0 && lengthRange.value[1] === 1800
  const statsDefault = JSON.stringify(modeStats.value) === JSON.stringify(defaultModeStats())
  const sortDefault =
    !isExplicitlySorted.value && sortBy.value === 'title' && sortOrder.value === 'asc'
  return (
    modesDefault && statusDefault && searchDefault && lengthDefault && statsDefault && sortDefault
  )
})

function resetFilters(): void {
  selectedModes.value = ['osu']
  selectedStatus.value = 'any'
  generalSearch.value = ''
  lengthRange.value = [0, 1800]
  modeStats.value = defaultModeStats()
  sortBy.value = 'title'
  sortOrder.value = 'asc'
  isExplicitlySorted.value = false
  criteriaCardRef.value?.resetFilters()
}

function buildFilterPayload(): Record<string, unknown> {
  const sources: string[] = []
  if (stableBackup.value) {
    sources.push('osu_db', 'local_scan')
  }
  if (lazerBackup.value) {
    sources.push('lazer_db')
  }

  return JSON.parse(
    JSON.stringify({
      modes: selectedModes.value,
      status: selectedStatus.value,
      modeStats: modeStats.value,
      lengthRange: lengthRange.value,
      generalSearch: generalSearch.value || '',
      dataSources: sources,
      sortBy: sortBy.value,
      sortOrder: sortOrder.value,
      page: page.value,
      pageSize: pageSize.value
    })
  )
}

async function executeFilter(minLoadingMs = 0): Promise<void> {
  const currentQueryId = ++activeQueryId
  isLoading.value = true
  const startTime = performance.now()
  try {
    const payload = buildFilterPayload()
    const result = (await window.electronAPI.database.filterBeatmaps(payload)) as {
      beatmapCount: number
      beatmapsetCount: number
      durationMs: number
      page: number
      pageSize: number
      rows: FilterRow[]
    }
    if (currentQueryId !== activeQueryId) return

    if (minLoadingMs > 0) {
      const elapsed = performance.now() - startTime
      if (elapsed < minLoadingMs) {
        await new Promise((resolve) => setTimeout(resolve, minLoadingMs - elapsed))
      }
      if (currentQueryId !== activeQueryId) return
    }

    rows.value = result.rows || []
    beatmapCount.value = result.beatmapCount || 0
    beatmapsetCount.value = result.beatmapsetCount || 0
    durationMs.value = result.durationMs || 0
  } catch (err) {
    if (currentQueryId === activeQueryId) {
      console.error('Failed to execute beatmap filter:', err)
    }
  } finally {
    if (currentQueryId === activeQueryId) {
      isLoading.value = false
    }
  }
}

function triggerFilterWithDebounce(resetPage = true, delay = 300, minLoadingMs = 400): void {
  if (debounceTimer) {
    clearTimeout(debounceTimer)
    debounceTimer = undefined
  }
  debounceTimer = setTimeout(() => {
    if (resetPage && page.value !== 1) {
      isResettingPage = true
      page.value = 1
    }
    void executeFilter(minLoadingMs)
  }, delay)
}

function handleToggleSort(columnKey: string): void {
  const isTextCol = ['title', 'version'].includes(columnKey)
  const firstOrder: 'asc' | 'desc' = isTextCol ? 'asc' : 'desc'
  const secondOrder: 'asc' | 'desc' = isTextCol ? 'desc' : 'asc'

  if (sortBy.value === columnKey) {
    if (sortOrder.value === firstOrder) {
      sortOrder.value = secondOrder
      isExplicitlySorted.value = true
    } else {
      isExplicitlySorted.value = false
      if ((generalSearch.value || '').trim() !== '') {
        sortBy.value = 'relevance'
      } else {
        sortBy.value = 'title'
        sortOrder.value = 'asc'
      }
    }
  } else {
    isExplicitlySorted.value = true
    sortBy.value = columnKey
    sortOrder.value = firstOrder
  }
}

watch(generalSearch, (newVal, oldVal) => {
  const trimmedNew = (newVal || '').trim()
  const trimmedOld = (oldVal || '').trim()

  if (trimmedNew !== '' && trimmedOld === '') {
    isExplicitlySorted.value = false
    sortBy.value = 'relevance'
  } else if (trimmedNew !== '' && !isExplicitlySorted.value) {
    sortBy.value = 'relevance'
  } else if (trimmedNew === '') {
    isExplicitlySorted.value = false
    if (sortBy.value === 'relevance') {
      sortBy.value = 'title'
      sortOrder.value = 'asc'
    }
  }
})

watch(
  [
    selectedModes,
    selectedStatus,
    generalSearch,
    lengthRange,
    modeStats,
    sortBy,
    sortOrder,
    stableBackup,
    lazerBackup
  ],
  () => triggerFilterWithDebounce(true, 300, 400),
  { deep: true }
)

watch([page, pageSize], () => {
  if (isResettingPage) {
    isResettingPage = false
    return
  }
  void executeFilter(200)
})

async function handleExport(): Promise<void> {
  if (beatmapCount.value === 0 || isExporting.value) return
  isExporting.value = true
  exportPercent.value = undefined
  exportStageText.value = isBundleExport.value
    ? t('backup.bundle.exporting')
    : t('filter.results.exporting')
  exportItemName.value = isBundleExport.value ? '' : t('backup.unified.modeManifestDesc')
  isCancelling.value = false
  lastExportedPath.value = ''

  let cleanupMulti: (() => void) | null = null
  let cleanupLocal: (() => void) | null = null

  try {
    cleanupMulti = window.electronAPI.multiBackup.onProgress((p) => {
      console.debug('[Export MultiBackup Progress]', p)
      if (p.total > 0) {
        exportPercent.value = Math.min(100, Math.round((p.current / p.total) * 100))
        exportStageText.value = `${p.stage.toUpperCase()}: ${p.current}/${p.total}`
        exportItemName.value = p.itemName
      }
    })
    cleanupLocal = window.electronAPI.backup.onLocalExportProgress((p) => {
      console.debug('[Export Local osz Progress]', p)
      if (p.total > 0) {
        exportPercent.value = Math.min(100, Math.round((p.current / p.total) * 100))
        exportStageText.value = t('backup.localProgress', {
          current: p.current,
          total: p.total,
          percent: p.percent
        })
        exportItemName.value = p.currentBeatmap || ''
      }
    })

    const payload = buildFilterPayload()

    // If packaging local .osz or replays, export complete structured bundle into chosen directory
    if (backupLocalBeatmaps.value || backupSelectedMapReplays.value) {
      const targetDir = await window.electronAPI.system.selectDirectory()
      if (!targetDir) {
        isExporting.value = false
        return
      }

      let sourceClient: ClientSourceType = 'stable'
      if (stableBackup.value && lazerBackup.value) {
        sourceClient = 'hybrid'
      } else if (lazerBackup.value) {
        sourceClient = 'lazer'
      }

      // Query all matching set IDs for current filter
      const filterResult = (await window.electronAPI.database.filterBeatmaps({
        ...payload,
        page: 1,
        pageSize: 50000
      })) as { rows: FilterRow[] }

      const setIds = Array.from(new Set(filterResult.rows.map((r) => r.beatmapsetId)))

      const request: UnifiedBackupRequest = {
        target: {
          mode: 'directoryBundle',
          parentDirectory: targetDir
        },
        sourceClient,
        includeBeatmaps: true,
        backupOnlineIds: backupOnlineIds.value,
        backupLocalBeatmaps: backupLocalBeatmaps.value,
        backupSelectedMapReplays: backupSelectedMapReplays.value,
        includeOrphanedAndExportedReplays: includeOrphanedAndExportedReplays.value,
        selectedSetIds: setIds.length > 0 ? setIds : null,
        selectedSkinIds: null,
        includeCollections: false,
        mergeCollectionNames: false,
        selectedCollectionKeys: null
      }

      const result = await window.electronAPI.multiBackup.runUnified(request)
      lastExportedPath.value = result.summary.outputPath || targetDir
      snackbarColor.value = result.warnings.length > 0 ? 'warning' : 'success'
      snackbarText.value =
        result.warnings.length > 0
          ? `${t('backup.bundle.success', { path: lastExportedPath.value })} (${t('backup.warnings.skippedSummary', { count: result.warnings.length })})`
          : t('backup.bundle.success', { path: lastExportedPath.value })
      showSnackbar.value = true
    } else {
      // Fast .bbak JSON manifest export
      const result = await window.electronAPI.database.exportFilteredBackup(payload)
      if (result.success) {
        lastExportedPath.value = result.filePath || ''
        snackbarColor.value = 'success'
        snackbarText.value = t('filter.results.exportSuccess', { count: result.count })
        showSnackbar.value = true
      } else if (result.error && result.error !== 'cancelled') {
        snackbarColor.value = 'error'
        snackbarText.value = t('filter.results.exportError')
        showSnackbar.value = true
      }
    }
  } catch (err) {
    console.error('Failed to export beatmaps:', err)
    snackbarColor.value = 'error'
    snackbarText.value = t('backup.error')
    showSnackbar.value = true
  } finally {
    cleanupMulti?.()
    cleanupLocal?.()
    isExporting.value = false
    isCancelling.value = false
    exportPercent.value = undefined
    exportStageText.value = ''
    exportItemName.value = ''
  }
}

async function cancelExport(): Promise<void> {
  if (!isExporting.value || isCancelling.value) return
  isCancelling.value = true
  try {
    await window.electronAPI.multiBackup.cancelExport()
  } catch (err) {
    console.warn('Failed to cancel export:', err)
  }
}

function openExportedPath(): void {
  if (lastExportedPath.value) {
    window.electronAPI.system.openPath(lastExportedPath.value)
  }
}

onMounted(() => {
  void executeFilter(0)
})
</script>

<style scoped>
.backup-beatmaps-tab {
  width: 100%;
}

.beatmaps-grid-layout {
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.beatmaps-left-column {
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: 20px;
}

.beatmaps-results-column {
  width: 100%;
}

:deep(.filter-criteria-island),
:deep(.backup-options-island),
:deep(.filter-results-island) {
  width: 100% !important;
  max-width: 100% !important;
  margin: 0 !important;
}

/* Wide / Maximized Viewport (>= 1180px) */
@media (min-width: 1180px) {
  .beatmaps-grid-layout {
    display: grid !important;
    grid-template-columns: 24rem minmax(0, 1fr) !important;
    gap: 1.25rem !important;
    align-items: start !important;
  }
}

@media (min-width: 1600px) {
  .beatmaps-grid-layout {
    grid-template-columns: 26.5rem minmax(0, 1fr) !important;
  }
}
</style>
