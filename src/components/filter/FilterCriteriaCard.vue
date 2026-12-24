<template>
  <div class="filter-criteria-card">
    <!-- General Search (Top, input only) -->
    <div class="mb-4">
      <UiInput
        v-model="generalSearch"
        size="md"
        :placeholder="$t('filter.searchPlaceholder')"
        prepend-icon="$fileSearch"
        clearable
      />
    </div>

    <!-- Mode Selection -->
    <div class="mb-4">
      <div class="mb-2 text-[0.8125rem] font-semibold text-ink-2">{{ $t('filter.gameMode') }}</div>
      <div class="flex flex-wrap gap-1.5" role="group" :aria-label="$t('filter.gameMode')">
        <button
          v-for="mode in GAME_MODES"
          :key="mode.value"
          type="button"
          class="inline-flex cursor-pointer items-center gap-1.5 rounded-[0.375rem] border px-3 py-1.5 text-[0.8125rem] font-medium transition-colors"
          :class="
            selectedModes.includes(mode.value)
              ? 'border-accent-pink/55 bg-accent-pink-soft text-accent-pink'
              : 'border-border bg-panel-muted/50 text-ink-2 hover:border-border-strong hover:text-ink'
          "
          :aria-pressed="selectedModes.includes(mode.value)"
          @click="toggleMode(mode.value)"
        >
          <span class="mode-icon text-sm leading-none">{{ mode.icon }}</span>
          <span>{{ mode.label }}</span>
        </button>
      </div>
    </div>

    <!-- Status Selection -->
    <div class="mb-4">
      <div class="mb-2 text-[0.8125rem] font-semibold text-ink-2">{{ $t('filter.status') }}</div>
      <div
        role="radiogroup"
        :aria-label="$t('filter.status')"
        class="flex flex-wrap gap-1.5"
      >
        <button
          v-for="opt in statusOptions"
          :key="opt"
          type="button"
          role="radio"
          :aria-checked="selectedStatus === opt"
          class="inline-flex cursor-pointer items-center rounded-[0.375rem] border px-3 py-1.5 text-[0.8125rem] font-medium transition-colors"
          :class="
            selectedStatus === opt
              ? 'border-accent-pink/55 bg-accent-pink-soft font-semibold text-accent-pink'
              : 'border-border bg-panel-muted/50 text-ink-2 hover:border-border-strong hover:text-ink'
          "
          :title="$t(`filter.statusOptions.${opt}`)"
          @click="selectedStatus = opt"
        >
          {{ $t(`filter.statusOptions.${opt}`) }}
        </button>
      </div>
    </div>

    <!-- Stats Ranges (Sliders) -->
    <CollapsibleRoot v-model:open="panelOpen" class="border-t border-border-subtle pt-2">
      <CollapsibleTrigger
        class="flex h-10 w-full cursor-pointer items-center justify-between px-0 text-left text-sm font-semibold text-ink transition-colors hover:text-accent-pink"
      >
        <span class="flex items-center gap-2">
          <AppIcon icon="$tuneVariant" :size="16" class="text-ink-muted" />
          {{ $t('filter.difficulty') }}
        </span>
        <AppIcon
          :icon="panelOpen ? '$chevronUp' : '$chevronDown'"
          :size="17"
          class="text-ink-2"
        />
      </CollapsibleTrigger>

      <CollapsibleContent class="pt-2 pb-1">
        <!-- Mode Tabs (when more than 1 mode is selected) -->
        <div v-if="selectedModes.length > 1" class="mb-3 flex flex-wrap gap-1 border-b border-border-subtle pb-2">
          <button
            v-for="modeKey in selectedModes"
            :key="modeKey"
            type="button"
            class="inline-flex cursor-pointer items-center gap-1 rounded-[0.375rem] px-2.5 py-1 text-[0.8125rem] font-medium transition-colors"
            :class="
              activeDifficultyMode === modeKey
                ? 'bg-accent-pink-soft text-accent-pink font-semibold'
                : 'text-ink-2 hover:bg-panel-hover hover:text-ink'
            "
            @click="activeDifficultyMode = modeKey"
          >
            <span class="mode-icon">{{ getModeIcon(modeKey) }}</span>
            <span>{{ getModeLabel(modeKey) }}</span>
          </button>
        </div>

        <div class="criteria-sliders-grid grid grid-cols-1 gap-x-5 gap-y-3.5 md:grid-cols-2">
          <!-- Stars Slider -->
          <div>
            <div class="mb-1 flex justify-between text-[0.8125rem]">
              <span class="font-medium text-ink-2">{{ $t('filter.stars') }}</span>
              <span
                class="tabular-nums"
                :class="isRangeModified(currentStats.stars, 0, 12) ? 'font-semibold text-accent-pink' : 'font-medium text-ink-muted'"
              >
                {{ currentStats.stars[0] }}★ - {{ currentStats.stars[1] }}★
              </span>
            </div>
            <UiSlider
              v-model="currentStats.stars"
              :min="0"
              :max="12"
              :step="0.1"
            />
          </div>

          <!-- BPM Slider -->
          <div>
            <div class="mb-1 flex justify-between text-[0.8125rem]">
              <span class="font-medium text-ink-2">{{ $t('filter.bpm') }}</span>
              <span
                class="tabular-nums"
                :class="isRangeModified(currentStats.bpm, 0, 400) ? 'font-semibold text-accent-pink' : 'font-medium text-ink-muted'"
              >
                {{ currentStats.bpm[0] }} - {{ currentStats.bpm[1] }}
              </span>
            </div>
            <UiSlider
              v-model="currentStats.bpm"
              :min="0"
              :max="400"
              :step="5"
            />
          </div>

          <!-- Length Slider -->
          <div>
            <div class="mb-1 flex justify-between text-[0.8125rem]">
              <span class="font-medium text-ink-2">{{ $t('filter.length') }}</span>
              <span
                class="tabular-nums"
                :class="isRangeModified(lengthRange, 0, 1800) ? 'font-semibold text-accent-pink' : 'font-medium text-ink-muted'"
              >
                {{ formatDuration(lengthRange[0]) }} - {{ formatDuration(lengthRange[1]) }}
              </span>
            </div>
            <UiSlider
              v-model="lengthRange"
              :min="0"
              :max="1800"
              :step="5"
            />
          </div>

          <!-- AR Slider (Only for osu, catch) -->
          <div v-if="showStat('ar')">
            <div class="mb-1 flex justify-between text-[0.8125rem]">
              <span class="font-medium text-ink-2">{{ $t('filter.ar') }}</span>
              <span
                class="tabular-nums"
                :class="isRangeModified(currentStats.ar, 0, 10) ? 'font-semibold text-accent-pink' : 'font-medium text-ink-muted'"
              >
                {{ currentStats.ar[0] }} - {{ currentStats.ar[1] }}
              </span>
            </div>
            <UiSlider
              v-model="currentStats.ar"
              :min="0"
              :max="10"
              :step="0.1"
            />
          </div>

          <!-- CS / Keys Slider (For osu, catch, mania; Mania has Keys 1-10) -->
          <div v-if="showStat('cs')">
            <div class="mb-1 flex justify-between text-[0.8125rem]">
              <span class="font-medium text-ink-2">{{
                activeDifficultyMode === 'mania' ? $t('filter.keys') : $t('filter.cs')
              }}</span>
              <span
                class="tabular-nums"
                :class="
                  isRangeModified(
                    currentStats.cs,
                    activeDifficultyMode === 'mania' ? 1 : 0,
                    10
                  )
                    ? 'font-semibold text-accent-pink'
                    : 'font-medium text-ink-muted'
                "
              >
                {{
                  activeDifficultyMode === 'mania'
                    ? $t('filter.keysRange', { min: currentStats.cs[0], max: currentStats.cs[1] })
                    : `${currentStats.cs[0]} - ${currentStats.cs[1]}`
                }}
              </span>
            </div>
            <UiSlider
              v-if="activeDifficultyMode === 'mania'"
              v-model="currentStats.cs"
              :min="1"
              :max="10"
              :step="1"
            />
            <UiSlider
              v-else
              v-model="currentStats.cs"
              :min="0"
              :max="10"
              :step="0.1"
            />
          </div>

          <!-- OD Slider -->
          <div v-if="showStat('od')">
            <div class="mb-1 flex justify-between text-[0.8125rem]">
              <span class="font-medium text-ink-2">{{ $t('filter.od') }}</span>
              <span
                class="tabular-nums"
                :class="isRangeModified(currentStats.od, 0, 10) ? 'font-semibold text-accent-pink' : 'font-medium text-ink-muted'"
              >
                {{ currentStats.od[0] }} - {{ currentStats.od[1] }}
              </span>
            </div>
            <UiSlider
              v-model="currentStats.od"
              :min="0"
              :max="10"
              :step="0.1"
            />
          </div>

          <!-- HP Slider -->
          <div v-if="showStat('hp')">
            <div class="mb-1 flex justify-between text-[0.8125rem]">
              <span class="font-medium text-ink-2">{{ $t('filter.hp') }}</span>
              <span
                class="tabular-nums"
                :class="isRangeModified(currentStats.hp, 0, 10) ? 'font-semibold text-accent-pink' : 'font-medium text-ink-muted'"
              >
                {{ currentStats.hp[0] }} - {{ currentStats.hp[1] }}
              </span>
            </div>
            <UiSlider
              v-model="currentStats.hp"
              :min="0"
              :max="10"
              :step="0.1"
            />
          </div>
        </div>
      </CollapsibleContent>
    </CollapsibleRoot>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { CollapsibleContent, CollapsibleRoot, CollapsibleTrigger } from 'reka-ui'
import { AppIcon, UiInput, UiSlider } from '@/components/ui'
import { type StatRanges, defaultStats, defaultModeStats, GAME_MODES, MODE_INFO_MAP } from './types'

function getModeLabel(modeKey: string): string {
  return MODE_INFO_MAP[modeKey]?.label ?? modeKey
}

function getModeIcon(modeKey: string): string {
  return MODE_INFO_MAP[modeKey]?.icon ?? ''
}

function isRangeModified(range: [number, number], min: number, max: number): boolean {
  return range[0] > min || range[1] < max
}

const statusOptions = [
  'any',
  'hasLeaderboard',
  'ranked',
  'loved',
  'approved',
  'qualified',
  'unranked'
]

const panelOpen = ref<boolean>(true)

const selectedModes = defineModel<string[]>('selectedModes', { default: () => ['osu'] })
const selectedStatus = defineModel<string>('selectedStatus', { default: 'any' })
const generalSearch = defineModel<string>('generalSearch', { default: '' })
const lengthRange = defineModel<[number, number]>('lengthRange', { default: () => [0, 1800] })

function toggleMode(modeValue: string): void {
  const next = new Set(selectedModes.value)
  if (next.has(modeValue)) {
    next.delete(modeValue)
  } else {
    next.add(modeValue)
  }
  selectedModes.value = Array.from(next)
}

const modeStats = defineModel<Record<string, StatRanges>>('modeStats', { required: true })

const activeDifficultyMode = ref<string>('osu')

watch(
  selectedModes,
  (modes) => {
    if (modes.length > 0 && !modes.includes(activeDifficultyMode.value)) {
      activeDifficultyMode.value = modes[0]
    }
  },
  { immediate: true }
)

const currentStats = computed<StatRanges>({
  get: () => {
    const m = activeDifficultyMode.value
    return modeStats.value[m] ?? defaultStats()
  },
  set: (val) => {
    const updated = { ...modeStats.value }
    updated[activeDifficultyMode.value] = { ...val }
    modeStats.value = updated
  }
})

function showStat(statKey: 'ar' | 'cs' | 'od' | 'hp'): boolean {
  const m = activeDifficultyMode.value
  if (statKey === 'ar') return ['osu', 'catch'].includes(m)
  if (statKey === 'cs') return ['osu', 'catch', 'mania'].includes(m)
  if (statKey === 'od') return ['osu', 'taiko', 'catch', 'mania'].includes(m)
  if (statKey === 'hp') return ['osu', 'taiko', 'catch', 'mania'].includes(m)
  return true
}

function formatDuration(sec: number): string {
  const m = Math.floor(sec / 60)
  const s = sec % 60
  return `${m}:${s < 10 ? '0' : ''}${s}`
}

function resetFilters(): void {
  selectedModes.value = ['osu']
  selectedStatus.value = 'any'
  generalSearch.value = ''
  lengthRange.value = [0, 1800]
  activeDifficultyMode.value = 'osu'
  modeStats.value = defaultModeStats()
}

defineExpose({
  resetFilters
})
</script>

<style scoped>
.mode-icon {
  font-family: 'osu-extra' !important;
  font-style: normal;
  display: inline-block;
  vertical-align: middle;
}

.filter-criteria-card {
  container-type: inline-size;
  container-name: criteria;
}

@container criteria (max-width: 490px) {
  .criteria-sliders-grid {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
