<template>
  <div class="filter-results-card">
    <!-- Header with Summary & Export Action -->
    <div class="mb-4 flex flex-wrap items-center justify-between gap-3">
      <div class="flex items-center">
        <UiSpinner v-if="isLoading" :size="18" class="mr-3" />
        <div class="text-[0.8125rem] text-ink-2">
          <span v-if="isLoading">{{ $t('filter.results.loading') }}</span>
          <span v-else class="tabular-nums">
            {{
              $t('filter.results.summary', {
                beatmaps: beatmapCount.toLocaleString(),
                sets: beatmapsetCount.toLocaleString(),
                ms: durationMs
              })
            }}
          </span>
        </div>
      </div>

      <!-- Action Buttons -->
      <div class="flex items-center gap-2">
        <UiButton
          icon="$translate"
          :variant="preferUnicode ? 'tonal' : 'outline'"
          size="sm"
          :title="$t('filter.results.unicodeTooltip')"
          :aria-label="$t('filter.results.unicodeTooltip')"
          @click="togglePreferUnicode"
        />
      </div>
    </div>

    <!-- Results Table Container with Top Progress Bar -->
    <div class="results-table-container mb-4 overflow-hidden rounded-lg border border-border-subtle bg-panel">
      <div v-if="isLoading" class="results-progress-bar">
        <UiProgressBar indeterminate size="xs" tone="pink" />
      </div>
      <div v-if="rows.length > 0 || isLoading" class="results-table-scroll overflow-auto">
        <table
          class="results-table w-full min-w-[660px] table-fixed border-collapse text-sm"
          :class="{ 'results-table--loading': isLoading }"
        >
          <thead>
            <tr>
              <!-- Title -->
              <th
                class="sortable-th title-col text-left font-bold"
                @click="emit('toggleSort', 'title')"
              >
                <div class="inline-flex cursor-pointer items-center whitespace-nowrap">
                  <span>{{ $t('filter.results.columns.title') }}</span>
                  <AppIcon
                    v-if="sortBy === 'title'"
                    :icon="sortOrder === 'asc' ? '$chevronUp' : '$chevronDown'"
                    :size="15"
                    class="ml-1 text-accent-pink"
                  />
                </div>
              </th>

              <!-- Difficulty Version -->
              <th
                class="sortable-th version-col text-left font-bold"
                @click="emit('toggleSort', 'version')"
              >
                <div class="inline-flex cursor-pointer items-center whitespace-nowrap">
                  <span>{{ $t('filter.results.columns.version') }}</span>
                  <AppIcon
                    v-if="sortBy === 'version'"
                    :icon="sortOrder === 'asc' ? '$chevronUp' : '$chevronDown'"
                    :size="15"
                    class="ml-1 text-accent-pink"
                  />
                </div>
              </th>

              <!-- Stars -->
              <th
                class="sortable-th stars-col text-center font-bold"
                @click="emit('toggleSort', 'stars')"
              >
                <div class="inline-flex cursor-pointer items-center justify-center whitespace-nowrap">
                  <span>{{ $t('filter.results.columns.stars') }}</span>
                  <AppIcon
                    v-if="sortBy === 'stars' || sortBy === 'difficulty'"
                    :icon="sortOrder === 'asc' ? '$chevronUp' : '$chevronDown'"
                    :size="15"
                    class="ml-1 text-accent-pink"
                  />
                </div>
              </th>

              <!-- BPM -->
              <th
                class="sortable-th bpm-col text-center font-bold"
                @click="emit('toggleSort', 'bpm')"
              >
                <div class="inline-flex cursor-pointer items-center justify-center whitespace-nowrap">
                  <span>{{ $t('filter.results.columns.bpm') }}</span>
                  <AppIcon
                    v-if="sortBy === 'bpm'"
                    :icon="sortOrder === 'asc' ? '$chevronUp' : '$chevronDown'"
                    :size="15"
                    class="ml-1 text-accent-pink"
                  />
                </div>
              </th>

              <!-- Stats (CS / AR / HP / OD) -->
              <th class="stats-col text-center font-bold">
                <div class="whitespace-nowrap">{{ $t('filter.results.columns.stats') }}</div>
              </th>

              <!-- Length -->
              <th
                class="sortable-th length-col text-right font-bold"
                @click="emit('toggleSort', 'length')"
              >
                <div class="inline-flex cursor-pointer items-center justify-end whitespace-nowrap">
                  <span>{{ $t('filter.results.columns.length') }}</span>
                  <AppIcon
                    v-if="sortBy === 'length'"
                    :icon="sortOrder === 'asc' ? '$chevronUp' : '$chevronDown'"
                    :size="15"
                    class="ml-1 text-accent-pink"
                  />
                </div>
              </th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="row in rows"
              :key="row.md5"
              class="border-b border-border-subtle/70 transition-colors last:border-b-0 hover:bg-panel-hover/50"
            >
              <!-- Title & Artist & Mapper -->
              <td class="title-col py-2.5">
                <div class="truncate font-medium text-ink" :title="getTitle(row)">
                  {{ getTitle(row) }}
                </div>
                <div
                  class="truncate text-[0.8125rem] text-ink-2"
                  :title="`${getArtist(row)} · ${row.creator}`"
                >
                  {{ getArtist(row) }} · <span class="text-ink-muted">{{ row.creator }}</span>
                </div>
              </td>

              <!-- Difficulty Version -->
              <td class="version-col py-2.5">
                <div class="truncate text-[0.8125rem] text-ink" :title="row.version">
                  <span class="mode-icon mr-1 text-accent-pink">{{ getModeIconByInt(row.modeInt) }}</span>
                  <span>{{ row.version }}</span>
                </div>
              </td>

              <!-- Stars Badge -->
              <td class="stars-col whitespace-nowrap py-2.5 text-center">
                <span
                  class="star-chip inline-flex items-center rounded-full px-2 py-0.5 text-xs font-bold"
                  :style="getStarChipStyle(row.stars)"
                >
                  {{ row.stars.toFixed(2) }}★
                </span>
              </td>

              <!-- BPM -->
              <td class="bpm-col whitespace-nowrap py-2.5 text-center text-[0.8125rem] font-medium text-ink">
                {{ Math.round(row.bpm) }}
              </td>

              <!-- Stats: CS / AR / HP / OD -->
              <td
                class="stats-col whitespace-nowrap py-2.5 text-center text-[0.8125rem] text-ink-2"
                :title="getStatsTooltip(row)"
              >
                {{ getStatsDisplay(row) }}
              </td>

              <!-- Length -->
              <td class="length-col whitespace-nowrap py-2.5 text-right text-[0.8125rem] text-ink-2">
                {{ formatDuration(row.lengthSec) }}
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <!-- Empty State (rendered outside wide min-w table so it centers cleanly) -->
      <div v-else class="flex flex-col items-center justify-center py-8 text-center text-ink-2">
        <AppIcon icon="$fileSearch" :size="36" class="mb-2 text-ink-muted" />
        <div class="text-sm">{{ $t('filter.results.empty') }}</div>
      </div>
    </div>

    <!-- Pagination & Page Size -->
    <div
      v-if="beatmapCount > 0"
      class="flex flex-wrap items-center justify-between gap-3 pt-2"
    >
      <div class="flex items-center gap-3">
        <span class="whitespace-nowrap text-xs text-ink-2">
          {{ $t('filter.results.pageSize') }}:
        </span>
        <UiSelect
          :model-value="pageSize"
          :items="[25, 50, 100]"
          size="sm"
          class="w-[90px]"
          @update:model-value="(val) => { if (val !== null) pageSize = Number(val) }"
        />
      </div>

      <UiPagination
        v-if="totalPages > 1"
        v-model="page"
        :total-pages="totalPages"
      />
    </div>

    <!-- Export Action Section & Progress (Below Table) -->
    <div class="mt-4 border-t border-border-subtle pt-3">
      <!-- Unified Progress Bar (Only visible while exporting, no UI log) -->
      <BackupProgressCard
        :active="isExporting"
        :stage-text="exportStageText || $t('filter.results.exporting')"
        :percent="exportPercent"
        :indeterminate="exportPercent === undefined || exportPercent <= 0"
        :detail-text="exportItemName"
        :can-cancel="canCancel"
        :is-cancelling="isCancelling"
        @cancel="$emit('cancelExport')"
      />

      <div class="flex items-center justify-end">
        <UiButton
          variant="primary"
          size="md"
          prepend-icon="$export"
          :loading="isExporting"
          :disabled="beatmapCount === 0 || isLoading || exportDisabled"
          class="px-5"
          @click="$emit('export')"
        >
          {{ isExporting ? $t('filter.results.exporting') : $t('filter.results.export') }}
        </UiButton>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import BackupProgressCard from '../backup/BackupProgressCard.vue'
import type { FilterRow } from './types'
import { STORAGE_KEYS } from '@/config/frontendConstants'
import {
  AppIcon,
  UiButton,
  UiPagination,
  UiProgressBar,
  UiSelect,
  UiSpinner
} from '@/components/ui'

function initPreferUnicode(): boolean {
  try {
    const saved = localStorage.getItem(STORAGE_KEYS.PREFER_UNICODE_METADATA)
    return saved !== null ? saved === 'true' : true
  } catch {
    return true
  }
}

const preferUnicode = ref<boolean>(initPreferUnicode())

function togglePreferUnicode(): void {
  preferUnicode.value = !preferUnicode.value
  try {
    localStorage.setItem(STORAGE_KEYS.PREFER_UNICODE_METADATA, String(preferUnicode.value))
  } catch {
    // Ignore storage write errors
  }
}

function getTitle(row: FilterRow): string {
  if (preferUnicode.value && row.titleUnicode && row.titleUnicode.trim()) {
    return row.titleUnicode
  }
  return row.title || row.titleUnicode || ''
}

function getArtist(row: FilterRow): string {
  if (preferUnicode.value && row.artistUnicode && row.artistUnicode.trim()) {
    return row.artistUnicode
  }
  return row.artist || row.artistUnicode || ''
}

const props = withDefaults(
  defineProps<{
    rows: FilterRow[]
    beatmapCount: number
    beatmapsetCount: number
    durationMs: number
    isLoading: boolean
    isExporting: boolean
    exportDisabled?: boolean
    exportPercent?: number
    exportStageText?: string
    exportItemName?: string
    canCancel?: boolean
    isCancelling?: boolean
    sortBy?: string
    sortOrder?: 'asc' | 'desc'
  }>(),
  {
    sortBy: 'stars',
    sortOrder: 'desc',
    exportDisabled: false,
    exportPercent: undefined,
    exportStageText: '',
    exportItemName: '',
    canCancel: false,
    isCancelling: false
  }
)

const emit = defineEmits<{
  (e: 'export'): void
  (e: 'cancelExport'): void
  (e: 'toggleSort', key: string): void
}>()

const page = defineModel<number>('page', { default: 1 })
const pageSize = defineModel<number>('pageSize', { default: 25 })

const totalPages = computed(() => {
  return Math.ceil(props.beatmapCount / pageSize.value) || 1
})

watch(pageSize, () => {
  page.value = 1
})

watch(totalPages, (newTotal) => {
  if (page.value > newTotal) {
    page.value = Math.max(1, newTotal)
  }
})

function formatDuration(sec: number): string {
  const m = Math.floor(sec / 60)
  const s = sec % 60
  return `${m}:${s < 10 ? '0' : ''}${s}`
}

// --- osu!lazer Star Difficulty Color Spectrum & Helpers ---
interface ColorStop {
  star: number
  rgb: [number, number, number]
}

const STAR_DIFFICULTY_SPECTRUM: readonly ColorStop[] = [
  { star: 0.1, rgb: [170, 170, 170] }, // #aaaaaa
  { star: 0.1, rgb: [66, 144, 251] }, // #4290fb
  { star: 1.25, rgb: [79, 192, 255] }, // #4fc0ff
  { star: 2.0, rgb: [79, 255, 213] }, // #4fffd5
  { star: 2.5, rgb: [124, 255, 79] }, // #7cff4f
  { star: 3.3, rgb: [246, 240, 92] }, // #f6f05c
  { star: 4.2, rgb: [255, 128, 104] }, // #ff8068
  { star: 4.9, rgb: [255, 78, 111] }, // #ff4e6f
  { star: 5.8, rgb: [198, 69, 184] }, // #c645b8
  { star: 6.7, rgb: [101, 99, 222] }, // #6563de
  { star: 7.7, rgb: [24, 21, 142] }, // #18158e
  { star: 9.0, rgb: [0, 0, 0] }, // #000000
  { star: 10.0, rgb: [0, 0, 0] } // #000000
]

const STAR_DIFFICULTY_TEXT_SPECTRUM: readonly ColorStop[] = [
  { star: 9.0, rgb: [246, 240, 92] }, // #f6f05c
  { star: 9.9, rgb: [255, 128, 104] }, // #ff8068
  { star: 10.6, rgb: [255, 78, 111] }, // #ff4e6f
  { star: 11.5, rgb: [198, 69, 184] }, // #c645b8
  { star: 12.4, rgb: [101, 99, 222] } // #6563de
]

const colorCache = new Map<number, { bg: string; text: string }>()

function sampleFromLinearGradient(
  gradient: readonly ColorStop[],
  point: number
): [number, number, number] {
  if (point < gradient[0].star) return gradient[0].rgb

  for (let i = 0; i < gradient.length - 1; i++) {
    const startStop = gradient[i]
    const endStop = gradient[i + 1]

    if (point >= endStop.star) continue

    const t = (point - startStop.star) / (endStop.star - startStop.star)
    return [
      Math.round(startStop.rgb[0] + t * (endStop.rgb[0] - startStop.rgb[0])),
      Math.round(startStop.rgb[1] + t * (endStop.rgb[1] - startStop.rgb[1])),
      Math.round(startStop.rgb[2] + t * (endStop.rgb[2] - startStop.rgb[2]))
    ]
  }

  return gradient[gradient.length - 1].rgb
}

function getStarDifficultyColor(stars: number): { bg: string; text: string } {
  const safeStars = typeof stars === 'number' && !isNaN(stars) && stars >= 0 ? stars : 0
  const rounded = Math.round(safeStars * 100) / 100
  const cached = colorCache.get(rounded)
  if (cached) return cached

  const bgRgb = sampleFromLinearGradient(STAR_DIFFICULTY_SPECTRUM, rounded)
  const bg = `rgb(${bgRgb[0]}, ${bgRgb[1]}, ${bgRgb[2]})`

  let text: string
  if (rounded < 6.5) {
    text = 'rgba(0, 0, 0, 0.75)'
  } else if (rounded < 9.0) {
    text = '#ffd966'
  } else {
    const textRgb = sampleFromLinearGradient(STAR_DIFFICULTY_TEXT_SPECTRUM, rounded)
    text = `rgb(${textRgb[0]}, ${textRgb[1]}, ${textRgb[2]})`
  }

  const result = { bg, text }
  colorCache.set(rounded, result)
  return result
}

function getStarChipStyle(stars: number): Record<string, string | undefined> {
  const { bg, text } = getStarDifficultyColor(stars)
  return {
    backgroundColor: bg,
    color: `${text} !important`,
    boxShadow: stars >= 9.0 ? '0 0 0 1px rgba(255, 255, 255, 0.25)' : undefined
  }
}

const MODE_INT_ICONS: Record<number, string> = {
  0: '\uE800',
  1: '\uE803',
  2: '\uE801',
  3: '\uE802'
}

function getModeIconByInt(modeInt: number): string {
  return MODE_INT_ICONS[modeInt] ?? ''
}

function formatStat(val: number | null | undefined): string {
  if (val === null || val === undefined || isNaN(val)) return '—'
  const rounded = Math.round(val * 10) / 10
  return rounded % 1 === 0 ? rounded.toFixed(0) : rounded.toFixed(1)
}

function getStatsDisplay(row: FilterRow): string {
  const hp = formatStat(row.hp)
  const od = formatStat(row.od)
  if (row.modeInt === 3) {
    const keys = Math.round(row.cs)
    return `${keys}K / — / ${hp} / ${od}`
  }
  if (row.modeInt === 1) {
    return `— / — / ${hp} / ${od}`
  }
  const cs = formatStat(row.cs)
  const ar = formatStat(row.ar)
  return `${cs} / ${ar} / ${hp} / ${od}`
}

function getStatsTooltip(row: FilterRow): string {
  const hp = formatStat(row.hp)
  const od = formatStat(row.od)
  if (row.modeInt === 3) {
    const keys = Math.round(row.cs)
    return `Keys: ${keys}K | HP: ${hp} | OD: ${od}`
  }
  if (row.modeInt === 1) {
    return `HP: ${hp} | OD: ${od}`
  }
  const cs = formatStat(row.cs)
  const ar = formatStat(row.ar)
  return `CS: ${cs} | AR: ${ar} | HP: ${hp} | OD: ${od}`
}
</script>

<style scoped>
.results-table-container {
  position: relative;
}

.results-progress-bar {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  z-index: 10;
}

.results-table-scroll {
  max-height: min(580px, calc(100vh - 280px));
  scrollbar-width: thin;
}

.results-table {
  font-family: var(--font-results-table) !important;
}

.results-table th,
.results-table td,
.results-table span:not(.mode-icon),
.results-table div {
  font-family: var(--font-results-table) !important;
}

.results-table .mode-icon {
  font-family: 'osu-extra' !important;
}

.results-table tbody {
  transition:
    opacity 0.25s cubic-bezier(0.4, 0, 0.2, 1),
    filter 0.25s ease;
}

.results-table--loading tbody {
  opacity: 0.38;
  filter: blur(0.5px);
  pointer-events: none;
}

.results-table th,
.results-table td {
  padding: 0 8px;
}

.results-table th:first-child,
.results-table td:first-child {
  padding-left: 14px;
}

.results-table th:last-child,
.results-table td:last-child {
  padding-right: 14px;
}

.results-table thead th {
  position: sticky;
  top: 0;
  z-index: 5;
  height: 36px;
  background-color: var(--color-panel-muted);
  color: var(--color-ink);
  box-shadow: inset 0 -1px 0 var(--color-border-subtle);
}

.title-col {
  min-width: 150px;
}

.version-col {
  width: 135px;
  min-width: 110px;
}

.stars-col {
  width: 72px;
  min-width: 72px;
}

.bpm-col {
  width: 60px;
  min-width: 60px;
}

.stats-col {
  width: 145px;
  min-width: 135px;
}

.length-col {
  width: 88px;
  min-width: 88px;
}

.bpm-col,
.stats-col,
.length-col {
  font-variant-numeric: tabular-nums;
}

.sortable-th {
  cursor: pointer;
  user-select: none;
  transition: color 0.15s ease;
}

.sortable-th:hover {
  color: var(--color-accent-pink);
}

.star-chip {
  font-weight: 700;
  letter-spacing: 0.02em;
  user-select: none;
  font-variant-numeric: tabular-nums;
}

.mode-icon {
  font-family: 'osu-extra' !important;
  font-style: normal;
  display: inline-block;
  vertical-align: middle;
}
</style>
