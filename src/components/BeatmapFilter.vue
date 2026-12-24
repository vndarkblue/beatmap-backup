<template>
  <AppViewShell :title="$t('filter.title')" :lang="currentLocale" wide>
    <AppForm class="filter-form-layout">
      <!-- 1. Filter Criteria Island -->
      <AppIsland
        icon="$filterVariant"
        card-class="filter-criteria-island"
        content-class="px-4 sm:px-6 pb-3"
      >
        <template #title>
          <div class="flex w-full items-center justify-between gap-2">
            <span>{{ $t('filter.criteriaTitle') }}</span>
            <UiButton
              icon="$restore"
              variant="ghost"
              size="sm"
              :lang="currentLocale"
              :disabled="isFilterDefault || isLoading"
              :title="$t('filter.resetAll')"
              :aria-label="$t('filter.resetAll')"
              @click="resetFilters"
            />
          </div>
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

      <hr class="filter-divider border-border-subtle" />

      <!-- 2. Results Preview Island -->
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
          :sort-by="sortBy"
          :sort-order="sortOrder"
          @export="handleExport"
          @toggle-sort="handleToggleSort"
        />
      </AppIsland>
    </AppForm>

    <!-- Notification Toast -->
    <UiToast
      v-model:open="showSnackbar"
      :message="snackbarText"
      :variant="snackbarColor === 'error' ? 'danger' : 'success'"
      :timeout="4000"
    />
  </AppViewShell>
</template>

<script setup lang="ts">
import { ref, watch, onMounted, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import AppViewShell from './common/AppViewShell.vue'
import AppIsland from './common/AppIsland.vue'
import AppForm from './common/AppForm.vue'
import FilterCriteriaCard from './filter/FilterCriteriaCard.vue'
import FilterResultsCard from './filter/FilterResultsCard.vue'
import { UiButton, UiToast } from '@/components/ui'
import { type StatRanges, defaultModeStats, type FilterRow } from './filter/types'

const { t, locale } = useI18n()
const currentLocale = computed(() => locale.value)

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

// Snackbar State
const showSnackbar = ref(false)
const snackbarText = ref('')
const snackbarColor = ref('success')

let debounceTimer: ReturnType<typeof setTimeout> | undefined
let isResettingPage = false
let activeQueryId = 0

function buildFilterPayload(): Record<string, unknown> {
  return JSON.parse(
    JSON.stringify({
      modes: selectedModes.value,
      status: selectedStatus.value,
      modeStats: modeStats.value,
      lengthRange: lengthRange.value,
      generalSearch: generalSearch.value || '',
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
    // If a newer query was fired while this was running, ignore stale response
    if (currentQueryId !== activeQueryId) return

    // Ensure smooth visual transition duration if requested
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
    executeFilter(minLoadingMs)
  }, delay)
}

function handleToggleSort(columnKey: string): void {
  const isTextCol = ['title', 'version'].includes(columnKey)
  const firstOrder: 'asc' | 'desc' = isTextCol ? 'asc' : 'desc'
  const secondOrder: 'asc' | 'desc' = isTextCol ? 'desc' : 'asc'

  if (sortBy.value === columnKey) {
    if (sortOrder.value === firstOrder) {
      // 2nd click: flip order
      sortOrder.value = secondOrder
      isExplicitlySorted.value = true
    } else {
      // 3rd click: deactivate (reset)
      isExplicitlySorted.value = false
      if ((generalSearch.value || '').trim() !== '') {
        sortBy.value = 'relevance'
      } else {
        sortBy.value = 'title'
        sortOrder.value = 'asc'
      }
    }
  } else {
    // 1st click on column
    isExplicitlySorted.value = true
    sortBy.value = columnKey
    sortOrder.value = firstOrder
  }
}

// Auto-switch to relevance when search keyword is introduced; restore default when cleared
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

// Watch filters to trigger debounced query with smooth 400ms transition
watch(
  [selectedModes, selectedStatus, generalSearch, lengthRange, modeStats, sortBy, sortOrder],
  () => triggerFilterWithDebounce(true, 300, 400),
  { deep: true }
)

// Watch pagination changes (smooth 200ms transition, ignores resets triggered by filter criteria)
watch([page, pageSize], () => {
  if (isResettingPage) {
    isResettingPage = false
    return
  }
  executeFilter(200)
})

async function handleExport(): Promise<void> {
  if (beatmapCount.value === 0 || isExporting.value) return
  isExporting.value = true
  try {
    const payload = buildFilterPayload()
    const result = await window.electronAPI.database.exportFilteredBackup(payload)
    if (result.success) {
      snackbarColor.value = 'success'
      snackbarText.value = t('filter.results.exportSuccess', { count: result.count })
      showSnackbar.value = true
    } else if (result.error && result.error !== 'cancelled') {
      snackbarColor.value = 'error'
      snackbarText.value = t('filter.results.exportError')
      showSnackbar.value = true
    }
  } catch (err) {
    console.error('Failed to export filtered beatmaps:', err)
    snackbarColor.value = 'error'
    snackbarText.value = t('filter.results.exportError')
    showSnackbar.value = true
  } finally {
    isExporting.value = false
  }
}

onMounted(() => {
  executeFilter()
})
</script>

<style scoped>
.filter-form-layout {
  width: 90%;
  max-width: 920px;
  margin: 0 auto;
  gap: 16px;
  transition: max-width 0.25s ease;
}

.filter-criteria-island,
.filter-results-island {
  width: 100% !important;
  max-width: 100% !important;
  margin: 0 !important;
}

.filter-criteria-island {
  margin-bottom: 0 !important;
}

.filter-divider {
  width: 100%;
  margin: -6px 0 !important;
  opacity: 0.5;
  border-color: var(--card-border-color) !important;
}

/* Wide / Maximized Viewport (>= 1280px) */
@media (min-width: 1280px) {
  .filter-form-layout {
    width: 96% !important;
    max-width: 1720px !important;
    display: grid !important;
    grid-template-columns: 430px minmax(0, 1fr) !important;
    gap: 24px !important;
    align-items: start !important;
  }

  .filter-criteria-island {
    position: sticky;
    top: 16px;
    max-height: calc(100vh - 120px);
    overflow-y: auto;
    overflow-x: hidden;
    scrollbar-width: thin;
  }

  .filter-divider {
    display: none !important;
  }
}

@media (min-width: 1600px) {
  .filter-form-layout {
    grid-template-columns: 460px minmax(0, 1fr) !important;
  }
}
</style>
