<template>
  <component
    :is="isDialogMode ? 'div' : AppIsland"
    :card-class="isDialogMode ? '' : 'mb-4'"
    :icon="isDialogMode ? undefined : '$fileDocument'"
  >
    <template v-if="!isDialogMode" #title>
      <div class="flex w-full items-center justify-between gap-2">
        <span>{{ $t('backup.skins.title') }}</span>
        <UiButton
          variant="ghost"
          size="sm"
          icon="$refresh"
          :loading="isLoading"
          :title="$t('backup.skins.title')"
          :aria-label="$t('backup.skins.title')"
          @click="() => loadSkins(true)"
        />
      </div>
    </template>

    <div v-if="!isDialogMode" class="mb-4 text-[0.8125rem] text-ink-2" :lang="currentLocale">
      {{ $t('backup.skins.subtitle') }}
    </div>

    <!-- Search & Filter Toolbar (only shown when skins exist, loading, or searching) -->
    <div
      v-if="displaySkins.length > 0 || searchQuery.trim().length > 0 || isLoading"
      class="mb-4 flex flex-wrap items-center justify-between gap-3"
    >
      <div class="flex min-w-0 flex-1 flex-wrap items-center gap-3">
        <UiInput
          v-model="searchQuery"
          size="md"
          prepend-icon="$fileSearch"
          :placeholder="$t('backup.skins.searchPlaceholder')"
          clearable
          class="w-full max-w-[22rem]"
        />
        <!-- Quick Source Select Options -->
        <div v-if="displaySkins.length > 0" class="flex flex-wrap items-center gap-1.5">
          <span class="mr-1 whitespace-nowrap text-[0.8125rem] text-ink-2">
            {{ $t('backup.skins.quickSelect') }}:
          </span>
          <UiTooltip v-if="hasStableSkins" :text="$t('backup.skins.selectStableTooltip')">
            <UiButton
              size="sm"
              :variant="isAllStableSelected ? 'stable' : 'stable-tonal'"
              :disabled="isLoading || filteredStableSkins.length === 0"
              @click="toggleSelectSource('stable')"
            >
              {{ $t('settings.database.stable') }}
            </UiButton>
          </UiTooltip>
          <UiTooltip v-if="hasLazerSkins" :text="$t('backup.skins.selectLazerTooltip')">
            <UiButton
              size="sm"
              :variant="isAllLazerSelected ? 'primary' : 'tonal'"
              :disabled="isLoading || filteredLazerSkins.length === 0"
              @click="toggleSelectSource('lazer')"
            >
              {{ $t('settings.database.lazer') }}
            </UiButton>
          </UiTooltip>
        </div>
      </div>
      <div class="flex flex-wrap items-center gap-3">
        <UiSwitch
          v-if="canMergeDuplicates && !isDialogMode"
          v-model="mergeDuplicateSkins"
          size="sm"
          :label="$t('backup.skins.mergeDuplicates')"
        />
      </div>
    </div>

    <!-- Error Alert -->
    <UiAlert
      v-if="errorMessage"
      variant="danger"
      closable
      class="mb-4"
      @close="errorMessage = ''"
    >
      {{ errorMessage }}
    </UiAlert>

    <!-- Warning Alert -->
    <UiAlert
      v-if="exportWarnings.length > 0"
      variant="warning"
      closable
      class="mb-4"
      @close="exportWarnings = []"
    >
      <div class="space-y-1 text-[0.8125rem]">
        <div class="font-semibold">
          {{ $t('backup.warnings.skippedSummary', { count: exportWarnings.length }) }}
        </div>
        <ul class="max-h-32 list-disc space-y-0.5 overflow-y-auto pl-4">
          <li v-for="(item, idx) in exportWarnings" :key="`${item.source}-${idx}`">
            {{
              $t('backup.warnings.skippedItem', {
                source: item.source,
                name: item.displayName,
                reason: item.reason
              })
            }}
          </li>
        </ul>
      </div>
    </UiAlert>

    <!-- Success Alert -->
    <UiAlert
      v-if="successMessage"
      variant="success"
      closable
      class="mb-4"
      @close="successMessage = ''"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="break-words">{{ successMessage }}</span>
        <UiButton
          v-if="lastExportedPath"
          size="sm"
          variant="secondary"
          prepend-icon="$folderOpen"
          @click="openExportedFolder"
        >
          {{ $t('backup.skins.openFolder') }}
        </UiButton>
      </div>
    </UiAlert>

    <!-- Skins Table Container with Top Progress Bar -->
    <div class="skins-table-container mb-4 overflow-hidden rounded-lg border border-border-subtle bg-panel">
      <div v-if="isLoading" class="skins-progress-bar">
        <UiProgressBar indeterminate size="xs" tone="pink" />
      </div>

      <!-- Table when skins are available -->
      <div v-if="filteredSkins.length > 0" class="skins-table-scroll overflow-auto">
        <table
          class="skins-table w-full min-w-[720px] table-fixed border-collapse text-sm"
          :class="{ 'skins-table--loading': isLoading }"
        >
          <thead>
            <tr>
              <th class="checkbox-col text-center">
                <UiCheckbox
                  class="justify-center [&>button]:mt-0"
                  :model-value="isIndeterminate ? 'indeterminate' : allSelected"
                  @update:model-value="(val) => toggleSelectAll(val === true)"
                />
              </th>
              <th
                class="sortable-th name-col text-left font-semibold"
                @click="handleToggleSort('name')"
              >
                <div class="inline-flex cursor-pointer items-center whitespace-nowrap">
                  <span>{{ $t('backup.skins.table.name') }}</span>
                  <AppIcon
                    v-if="sortBy === 'name'"
                    :icon="sortOrder === 'asc' ? '$chevronUp' : '$chevronDown'"
                    :size="15"
                    class="ml-1 text-accent-pink"
                  />
                </div>
              </th>
              <th
                class="sortable-th creator-col text-left font-semibold"
                @click="handleToggleSort('creator')"
              >
                <div class="inline-flex cursor-pointer items-center whitespace-nowrap">
                  <span>{{ $t('backup.skins.table.creator') }}</span>
                  <AppIcon
                    v-if="sortBy === 'creator'"
                    :icon="sortOrder === 'asc' ? '$chevronUp' : '$chevronDown'"
                    :size="15"
                    class="ml-1 text-accent-pink"
                  />
                </div>
              </th>
              <th
                class="sortable-th files-col text-center font-semibold"
                @click="handleToggleSort('fileCount')"
              >
                <div class="inline-flex cursor-pointer items-center justify-center whitespace-nowrap">
                  <span>{{ $t('backup.skins.table.files') }}</span>
                  <AppIcon
                    v-if="sortBy === 'fileCount'"
                    :icon="sortOrder === 'asc' ? '$chevronUp' : '$chevronDown'"
                    :size="15"
                    class="ml-1 text-accent-pink"
                  />
                </div>
              </th>
              <th
                class="sortable-th size-col text-center font-semibold"
                @click="handleToggleSort('totalBytes')"
              >
                <div class="inline-flex cursor-pointer items-center justify-center whitespace-nowrap">
                  <span>{{ $t('backup.skins.table.size') }}</span>
                  <AppIcon
                    v-if="sortBy === 'totalBytes'"
                    :icon="sortOrder === 'asc' ? '$chevronUp' : '$chevronDown'"
                    :size="15"
                    class="ml-1 text-accent-pink"
                  />
                </div>
              </th>
              <th
                class="sortable-th source-col text-center font-semibold"
                @click="handleToggleSort('source')"
              >
                <div class="inline-flex cursor-pointer items-center justify-center whitespace-nowrap">
                  <span>{{ $t('backup.skins.table.source') }}</span>
                  <AppIcon
                    v-if="sortBy === 'source'"
                    :icon="sortOrder === 'asc' ? '$chevronUp' : '$chevronDown'"
                    :size="15"
                    class="ml-1 text-accent-pink"
                  />
                </div>
              </th>
              <th
                class="sortable-th classification-col text-center font-semibold"
                @click="handleToggleSort('classification')"
              >
                <div class="inline-flex cursor-pointer items-center justify-center whitespace-nowrap">
                  <span>{{ $t('backup.skins.table.classification') }}</span>
                  <AppIcon
                    v-if="sortBy === 'classification'"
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
              v-for="skin in filteredSkins"
              :key="skin.id"
              class="border-b border-border-subtle/70 transition-colors last:border-b-0 hover:bg-panel-hover/50"
              :class="{ 'bg-accent-pink/6': isSkinSelected(skin) }"
            >
              <td class="checkbox-col text-center">
                <UiCheckbox
                  class="justify-center [&>button]:mt-0"
                  :model-value="isSkinSelected(skin)"
                  @update:model-value="(val) => toggleSkin(skin, val === true)"
                />
              </td>
              <td class="name-col truncate font-medium text-ink" :title="skin.name">
                {{ skin.name }}
              </td>
              <td class="creator-col truncate text-ink-2" :title="skin.creator || ''">
                {{ skin.creator || '—' }}
              </td>
              <td class="files-col text-center tabular-nums text-ink">{{ skin.fileCount.toLocaleString() }}</td>
              <td class="size-col text-center tabular-nums text-ink">{{ formatSize(skin.totalBytes) }}</td>
              <td class="source-col text-center">
                <UiBadge
                  size="xs"
                  :variant="skin.source === 'both' ? 'cyan' : skin.source === 'stable' ? 'stable' : 'pink'"
                >
                  {{ skin.source === 'both' ? $t('backup.collection.sources.both') : skin.source }}
                </UiBadge>
              </td>
              <td class="classification-col text-center">
                <SkinClassificationBadge :classification="skin.classification" />
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <!-- Empty State -->
      <div v-else-if="!isLoading" class="flex flex-col items-center justify-center py-8 text-center text-ink-2">
        <AppIcon icon="$helpCircleOutline" :size="44" class="mb-2 opacity-50" />
        <div class="text-sm">{{ $t('backup.skins.noSkinsFound') }}</div>
      </div>
    </div>

    <!-- Export Progress & Cancel Section -->
    <BackupProgressCard
      :active="isExporting"
      :stage-text="$t('backup.skins.exportingProgress', { current: exportProgress.current, total: exportProgress.total })"
      :percent="exportProgress.percent"
      :detail-text="exportProgress.currentSkin"
      :can-cancel="true"
      :is-cancelling="isCancelling"
      @cancel="cancelExport"
    />

    <!-- Action Toolbar (Custom / Standalone mode only, when skins exist) -->
    <div
      v-if="!isDialogMode && (displaySkins.length > 0 || isExporting)"
      class="mt-4 flex items-center justify-between gap-3"
    >
      <div class="text-[0.8125rem] tabular-nums text-ink-2">
        {{ $t('backup.unified.selectedSkinsSummary', { selected: visibleSelectedCount, total: displaySkins.length }) }}
      </div>
      <UiButton
        variant="primary"
        size="md"
        class="px-5"
        :disabled="selectedSkinIds.length === 0 || isExporting"
        :loading="isExporting"
        prepend-icon="$export"
        @click="exportSelectedSkins"
      >
        {{ isExporting ? $t('backup.skins.exporting') : $t('backup.skins.exportSelected') }}
      </UiButton>
    </div>
  </component>
</template>

<script setup lang="ts">
import { ref, computed, watch, onMounted, onBeforeUnmount } from 'vue'
import { useI18n } from 'vue-i18n'
import AppIsland from '../common/AppIsland.vue'
import BackupProgressCard from './BackupProgressCard.vue'
import type {
  BackupSkippedItem,
  ClientSourceType,
  SkinRecord
} from '@/bindings/tauri'
import SkinClassificationBadge from './SkinClassificationBadge.vue'
import {
  AppIcon,
  UiAlert,
  UiBadge,
  UiButton,
  UiCheckbox,
  UiInput,
  UiProgressBar,
  UiSwitch,
  UiTooltip
} from '@/components/ui'

interface MergedSkinRecord extends Omit<SkinRecord, 'source'> {
  source: ClientSourceType | 'both'
  mergedIds?: string[]
}

const props = withDefaults(
  defineProps<{
    currentLocale: string
    modelValueSelectedSkinIds?: string[]
    mergeDuplicateSkins?: boolean
    sources?: { stable: boolean; lazer: boolean }
    dialogMode?: boolean
  }>(),
  {
    modelValueSelectedSkinIds: undefined,
    mergeDuplicateSkins: undefined,
    sources: () => ({ stable: true, lazer: true }),
    dialogMode: false
  }
)

const emit = defineEmits<{
  (e: 'update:modelValueSelectedSkinIds', val: string[]): void
  (e: 'update:mergeDuplicateSkins', val: boolean): void
}>()

const { t } = useI18n()

type SkinSortColumn =
  | 'name'
  | 'creator'
  | 'fileCount'
  | 'totalBytes'
  | 'source'
  | 'classification'

const sortBy = ref<SkinSortColumn | null>(null)
const sortOrder = ref<'asc' | 'desc'>('asc')
const internalMergeDuplicateSkins = ref(true)
const mergeDuplicateSkins = computed({
  get: () => props.mergeDuplicateSkins ?? internalMergeDuplicateSkins.value,
  set: (val: boolean) => {
    internalMergeDuplicateSkins.value = val
    emit('update:mergeDuplicateSkins', val)
  }
})
const canMergeDuplicates = computed(() => Boolean(props.sources?.stable && props.sources?.lazer))
const isDialogMode = computed(() => Boolean(props.dialogMode))

const isCancelling = ref(false)
const exportWarnings = ref<BackupSkippedItem[]>([])
const exportProgress = ref({
  current: 0,
  total: 0,
  percent: 0,
  currentSkin: ''
})
let unlistenProgress: (() => void) | null = null

const CLASSIFICATION_ORDER: Record<string, number> = {
  universal: 1,
  partial_stable: 2,
  lazer_only: 3
}

function handleToggleSort(columnKey: SkinSortColumn): void {
  const isNumeric = ['fileCount', 'totalBytes'].includes(columnKey)
  const firstOrder: 'asc' | 'desc' = isNumeric ? 'desc' : 'asc'
  const secondOrder: 'asc' | 'desc' = isNumeric ? 'asc' : 'desc'

  if (sortBy.value === columnKey) {
    if (sortOrder.value === firstOrder) {
      sortOrder.value = secondOrder
    } else {
      sortBy.value = null
      sortOrder.value = 'asc'
    }
  } else {
    sortBy.value = columnKey
    sortOrder.value = firstOrder
  }
}

const skins = ref<SkinRecord[]>([])

const displaySkins = computed<MergedSkinRecord[]>(() => {
  if (!mergeDuplicateSkins.value || !canMergeDuplicates.value) {
    return skins.value
  }

  const map = new Map<string, MergedSkinRecord>()
  for (const skin of skins.value) {
    const key = skin.name.trim().toLowerCase()
    const existing = map.get(key)
    if (!existing) {
      map.set(key, { ...skin, mergedIds: [skin.id] })
    } else {
      const isExistingStable = existing.source === 'stable'
      const isCurrentStable = skin.source === 'stable'
      const primarySkin = isCurrentStable && !isExistingStable ? skin : existing
      const secondarySkin = isCurrentStable && !isExistingStable ? existing : skin
      const mergedIds = [...(existing.mergedIds || [existing.id]), skin.id]

      map.set(key, {
        ...primarySkin,
        source: existing.source !== skin.source ? 'both' : existing.source,
        creator: primarySkin.creator || secondarySkin.creator,
        fileCount: Math.max(primarySkin.fileCount, secondarySkin.fileCount),
        totalBytes: Math.max(primarySkin.totalBytes, secondarySkin.totalBytes),
        mergedIds
      })
    }
  }

  return Array.from(map.values())
})

function isSkinSelected(skin: MergedSkinRecord): boolean {
  if (skin.mergedIds && skin.mergedIds.length > 0) {
    return skin.mergedIds.some((id) => selectedSkinIds.value.includes(id))
  }
  return selectedSkinIds.value.includes(skin.id)
}

function toggleSkin(skin: MergedSkinRecord, checked: boolean | null): void {
  const idsToModify = skin.mergedIds && skin.mergedIds.length > 0 ? skin.mergedIds : [skin.id]
  const currentSet = new Set(selectedSkinIds.value)
  if (checked) {
    for (const id of idsToModify) {
      currentSet.add(id)
    }
  } else {
    for (const id of idsToModify) {
      currentSet.delete(id)
    }
  }
  selectedSkinIds.value = Array.from(currentSet)
}

const visibleSelectedCount = computed(() => {
  return displaySkins.value.filter((s) => isSkinSelected(s)).length
})

const selectedSkinIds = computed({
  get: () => props.modelValueSelectedSkinIds ?? internalSelectedSkinIds.value,
  set: (val) => {
    internalSelectedSkinIds.value = val
    emit('update:modelValueSelectedSkinIds', val)
  }
})
const internalSelectedSkinIds = ref<string[]>([])
const searchQuery = ref('')
const isLoading = ref(false)
const isExporting = ref(false)
const errorMessage = ref('')
const successMessage = ref('')

const filteredSkins = computed(() => {
  const query = searchQuery.value.trim().toLowerCase()
  let list = displaySkins.value
  if (query) {
    list = list.filter(
      (s) =>
        s.name.toLowerCase().includes(query) ||
        (s.creator && s.creator.toLowerCase().includes(query))
    )
  }

  if (!sortBy.value) return list

  const col = sortBy.value
  const order = sortOrder.value === 'asc' ? 1 : -1

  return [...list].sort((a, b) => {
    let cmp = 0
    switch (col) {
      case 'name':
        cmp = a.name.localeCompare(b.name, undefined, { sensitivity: 'base', numeric: true })
        break
      case 'creator':
        cmp = (a.creator || '').localeCompare(b.creator || '', undefined, {
          sensitivity: 'base',
          numeric: true
        })
        break
      case 'fileCount':
        cmp = a.fileCount - b.fileCount
        break
      case 'totalBytes':
        cmp = a.totalBytes - b.totalBytes
        break
      case 'source':
        cmp = a.source.localeCompare(b.source)
        break
      case 'classification': {
        const orderA = CLASSIFICATION_ORDER[a.classification] ?? 99
        const orderB = CLASSIFICATION_ORDER[b.classification] ?? 99
        cmp = orderA - orderB
        break
      }
    }

    if (cmp === 0) {
      return a.name.localeCompare(b.name, undefined, { sensitivity: 'base', numeric: true })
    }
    return cmp * order
  })
})

function isSourceMatch(skin: MergedSkinRecord, target: 'stable' | 'lazer'): boolean {
  if (skin.source === 'both') return true
  return skin.source === target
}

const hasStableSkins = computed(() =>
  displaySkins.value.some((s) => isSourceMatch(s, 'stable'))
)
const hasLazerSkins = computed(() =>
  displaySkins.value.some((s) => isSourceMatch(s, 'lazer'))
)

const filteredStableSkins = computed(() =>
  filteredSkins.value.filter((s) => isSourceMatch(s, 'stable'))
)
const filteredLazerSkins = computed(() =>
  filteredSkins.value.filter((s) => isSourceMatch(s, 'lazer'))
)

const isAllStableSelected = computed(() => {
  if (filteredStableSkins.value.length === 0) return false
  const allStableSelected = filteredStableSkins.value.every((s) => isSkinSelected(s))
  const anyLazerOnlySelected = filteredSkins.value.some(
    (s) => s.source === 'lazer' && isSkinSelected(s)
  )
  return allStableSelected && !anyLazerOnlySelected
})

const isAllLazerSelected = computed(() => {
  if (filteredLazerSkins.value.length === 0) return false
  const allLazerSelected = filteredLazerSkins.value.every((s) => isSkinSelected(s))
  const anyStableOnlySelected = filteredSkins.value.some(
    (s) => s.source === 'stable' && isSkinSelected(s)
  )
  return allLazerSelected && !anyStableOnlySelected
})

function toggleSelectSource(target: 'stable' | 'lazer'): void {
  const isCurrentlyTarget =
    target === 'stable' ? isAllStableSelected.value : isAllLazerSelected.value

  const newSelected = new Set(selectedSkinIds.value)

  if (isCurrentlyTarget) {
    const matching = target === 'stable' ? filteredStableSkins.value : filteredLazerSkins.value
    for (const skin of matching) {
      newSelected.delete(skin.id)
      if (skin.mergedIds) {
        for (const mid of skin.mergedIds) {
          newSelected.delete(mid)
        }
      }
    }
  } else {
    const targetMatching =
      target === 'stable' ? filteredStableSkins.value : filteredLazerSkins.value
    const otherExclusive = filteredSkins.value.filter(
      (s) => s.source === (target === 'stable' ? 'lazer' : 'stable')
    )

    for (const skin of otherExclusive) {
      newSelected.delete(skin.id)
      if (skin.mergedIds) {
        for (const mid of skin.mergedIds) {
          newSelected.delete(mid)
        }
      }
    }

    for (const skin of targetMatching) {
      newSelected.add(skin.id)
      if (skin.mergedIds) {
        for (const mid of skin.mergedIds) {
          newSelected.add(mid)
        }
      }
    }
  }

  selectedSkinIds.value = Array.from(newSelected)
}

const allSelected = computed(() => {
  return (
    filteredSkins.value.length > 0 &&
    filteredSkins.value.every((s) => isSkinSelected(s))
  )
})

const isIndeterminate = computed(() => {
  const count = filteredSkins.value.filter((s) =>
    isSkinSelected(s)
  ).length
  return count > 0 && count < filteredSkins.value.length
})

function toggleSelectAll(val: boolean | null): void {
  if (val) {
    const allIds = new Set(selectedSkinIds.value)
    for (const skin of filteredSkins.value) {
      allIds.add(skin.id)
      if (skin.mergedIds) {
        for (const mid of skin.mergedIds) {
          allIds.add(mid)
        }
      }
    }
    selectedSkinIds.value = Array.from(allIds)
  } else {
    const removeSet = new Set<string>()
    for (const skin of filteredSkins.value) {
      removeSet.add(skin.id)
      if (skin.mergedIds) {
        for (const mid of skin.mergedIds) {
          removeSet.add(mid)
        }
      }
    }
    selectedSkinIds.value = selectedSkinIds.value.filter((id) => !removeSet.has(id))
  }
}

function formatSize(bytes: number): string {
  if (!bytes || bytes <= 0) return '—'
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

async function loadSkins(forceRefresh = false): Promise<void> {
  isLoading.value = true
  errorMessage.value = ''
  try {
    if (!forceRefresh && window.electronAPI.multiBackup?.getCachedSkins) {
      try {
        const cached = await window.electronAPI.multiBackup.getCachedSkins()
        if (cached && cached.length > 0) {
          skins.value = cached
          isLoading.value = false
          return
        }
      } catch (err: unknown) {
        console.warn('Failed to load cached skins, falling back to disk scan:', err)
      }
    }

    const settings = await window.electronAPI.settings.get()
    const collected: SkinRecord[] = []

    if (props.sources?.stable && settings.osuStablePath) {
      try {
        const stableSkins = await window.electronAPI.multiBackup.scanSkins(
          'stable',
          settings.osuStablePath
        )
        collected.push(...stableSkins)
      } catch (err: unknown) {
        console.warn('Stable skin scan error:', err)
      }
    }

    if (props.sources?.lazer && settings.osuLazerPath) {
      try {
        const lazerSkins = await window.electronAPI.multiBackup.scanSkins(
          'lazer',
          settings.osuLazerPath
        )
        collected.push(...lazerSkins)
      } catch (err: unknown) {
        console.warn('Lazer skin scan error:', err)
      }
    }

    skins.value = collected
  } catch (err: unknown) {
    const isTauriRuntime = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
    if (isTauriRuntime) {
      errorMessage.value = err instanceof Error ? err.message : String(err)
    }
  } finally {
    isLoading.value = false
  }
}

const lastExportedPath = ref('')

async function openExportedFolder(): Promise<void> {
  if (!lastExportedPath.value) return
  try {
    await window.electronAPI.system.openPath(lastExportedPath.value)
  } catch (err: unknown) {
    console.warn('Failed to open exported folder:', err)
  }
}

async function cancelExport(): Promise<void> {
  if (!isExporting.value || isCancelling.value) return
  isCancelling.value = true
  console.debug(`[${new Date().toLocaleTimeString()}] ${t('backup.skins.cancelExport')}...`)
  try {
    await window.electronAPI.multiBackup.cancelExport()
  } catch (err: unknown) {
    console.warn('Failed to cancel skin export:', err)
  }
}

async function exportSelectedSkins(): Promise<void> {
  if (selectedSkinIds.value.length === 0) return
  isExporting.value = true
  isCancelling.value = false
  errorMessage.value = ''
  successMessage.value = ''
  exportWarnings.value = []
  exportProgress.value = {
    current: 0,
    total: selectedSkinIds.value.length,
    percent: 0,
    currentSkin: ''
  }

  console.debug(
    `[${new Date().toLocaleTimeString()}] Starting export of ${selectedSkinIds.value.length} skin(s)...`
  )

  try {
    const targetDir = await window.electronAPI.system.selectDirectory()
    if (!targetDir) {
      isExporting.value = false
      return
    }

    console.debug(`[${new Date().toLocaleTimeString()}] Target folder: ${targetDir}`)

    const selectedSet = new Set(selectedSkinIds.value)
    const chosenSkins = skins.value.filter((s) => selectedSet.has(s.id))
    const hasStable = chosenSkins.some((s) => s.source === 'stable')
    const hasLazer = chosenSkins.some((s) => s.source === 'lazer')
    const sourceClient: ClientSourceType =
      hasStable && hasLazer
        ? 'hybrid'
        : hasLazer
          ? 'lazer'
          : hasStable
            ? 'stable'
            : props.sources?.stable && props.sources?.lazer
              ? 'hybrid'
              : props.sources?.lazer
                ? 'lazer'
                : 'stable'

    const result = await window.electronAPI.multiBackup.runUnified({
      target: {
        mode: 'directoryBundle',
        parentDirectory: targetDir
      },
      sourceClient,
      includeBeatmaps: false,
      backupOnlineIds: false,
      backupLocalBeatmaps: false,
      backupSelectedMapReplays: false,
      includeOrphanedAndExportedReplays: false,
      selectedSetIds: null,
      selectedSkinIds: selectedSkinIds.value,
      includeCollections: false,
      mergeCollectionNames: false,
      selectedCollectionKeys: null
    })
    const outPath = result.summary.outputPath || targetDir
    lastExportedPath.value = outPath
    exportWarnings.value = result.warnings ?? []
    console.debug(
      `[${new Date().toLocaleTimeString()}] Export completed successfully. Total: ${result.summary.totalSkins} skin(s). Saved bundle to: ${outPath}`
    )
    successMessage.value = t('backup.skins.exportSuccess', {
      count: result.summary.totalSkins,
      path: outPath
    })
  } catch (err: unknown) {
    const errStr = err instanceof Error ? err.message : String(err)
    if (errStr.toLowerCase().includes('cancel')) {
      console.debug(`[${new Date().toLocaleTimeString()}] ${t('backup.skins.exportCancelled')}`)
      errorMessage.value = t('backup.skins.exportCancelled')
    } else {
      errorMessage.value = errStr
      console.debug(`[${new Date().toLocaleTimeString()}] Error: ${errStr}`)
    }
  } finally {
    isExporting.value = false
    isCancelling.value = false
  }
}

watch(
  [() => props.sources?.stable, () => props.sources?.lazer],
  ([newStable, newLazer], [oldStable, oldLazer]) => {
    if (newStable !== oldStable || newLazer !== oldLazer) {
      loadSkins(true)
    }
  }
)

onMounted(() => {
  loadSkins()
  if (window.electronAPI.multiBackup?.onProgress) {
    unlistenProgress = window.electronAPI.multiBackup.onProgress((p) => {
      if (p.stage === 'skins') {
        const percent = p.total > 0 ? Math.round((p.current / p.total) * 100) : 0
        exportProgress.value = {
          current: p.current,
          total: p.total,
          percent,
          currentSkin: p.itemName.replace(/^Skin:\s*/, '')
        }
        console.debug(`[${new Date().toLocaleTimeString()}] (${p.current}/${p.total}) ${p.itemName}`)
      }
    })
  }
})

onBeforeUnmount(() => {
  unlistenProgress?.()
})
</script>

<style scoped>
.skins-table-container {
  position: relative;
}

.skins-progress-bar {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  z-index: 10;
}

.skins-table-scroll {
  max-height: min(520px, calc(100vh - 300px));
  scrollbar-width: thin;
}

.skins-table tbody {
  transition:
    opacity 0.25s cubic-bezier(0.4, 0, 0.2, 1),
    filter 0.25s ease;
}

.skins-table--loading tbody {
  opacity: 0.38;
  filter: blur(0.5px);
  pointer-events: none;
}

.skins-table th,
.skins-table td {
  padding: 6px 8px;
}

.skins-table th:first-child,
.skins-table td:first-child {
  padding-left: 14px;
}

.skins-table th:last-child,
.skins-table td:last-child {
  padding-right: 14px;
}

.skins-table thead th {
  position: sticky;
  top: 0;
  z-index: 5;
  height: 36px;
  background-color: var(--color-panel-muted);
  color: var(--color-ink);
  box-shadow: inset 0 -1px 0 var(--color-border-subtle);
}

.sortable-th {
  cursor: pointer;
  user-select: none;
  transition: color 0.15s ease;
}

.sortable-th:hover {
  color: var(--color-accent-pink);
}

.checkbox-col {
  width: 48px;
  min-width: 48px;
}

.name-col {
  min-width: 180px;
}

.creator-col {
  width: 140px;
  min-width: 110px;
}

.files-col {
  width: 90px;
  min-width: 80px;
}

.size-col {
  width: 100px;
  min-width: 90px;
}

.source-col {
  width: 95px;
  min-width: 85px;
}

.classification-col {
  width: 160px;
  min-width: 140px;
}
</style>
