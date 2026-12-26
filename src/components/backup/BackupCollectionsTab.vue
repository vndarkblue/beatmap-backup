<template>
  <div class="backup-collections-tab">
    <!-- 1. Main Collection Content (Plain div in dialogMode to eliminate nested cards & redundant header) -->
    <component
      :is="isDialogMode ? 'div' : AppIsland"
      :card-class="isDialogMode ? '' : 'mb-4'"
      :icon="isDialogMode ? undefined : '$databaseOutline'"
    >
      <template v-if="!isDialogMode" #title>
        <div class="flex w-full items-center justify-between">
          <span>{{ $t('backup.collections.title') }}</span>
        </div>
      </template>

      <div v-if="!isDialogMode" class="mb-4 text-[0.8125rem] text-ink-2" :lang="currentLocale">
        {{ $t('backup.collections.subtitle') }}
      </div>

      <!-- Sources & Content Options for Collections (Custom / Standalone mode only) -->
      <template v-if="!isDialogMode">
        <div class="flex flex-col gap-4 sm:flex-row sm:items-stretch">
          <!-- Sources Column -->
          <template v-if="!hideSourceToggles">
            <div class="flex-1 sm:pr-4">
              <div class="mt-1 mb-3 text-sm font-bold text-ink" :lang="currentLocale">
                {{ $t('backup.sources.title') }}
              </div>
              <div class="grid grid-cols-2 gap-2.5 pl-1">
                <UiClientToggle
                  v-model="stableBackup"
                  client="stable"
                  :disabled="!isStablePathValid"
                  :subtitle="!isStablePathValid ? $t('settings.database.notConfigured') : undefined"
                  :label="$t('settings.database.stable')"
                  :lang="currentLocale"
                />
                <UiClientToggle
                  v-model="lazerBackup"
                  client="lazer"
                  :disabled="!isLazerPathValid"
                  :subtitle="!isLazerPathValid ? $t('settings.database.notConfigured') : undefined"
                  :label="$t('settings.database.lazer')"
                  :lang="currentLocale"
                />
              </div>
            </div>

            <div class="mx-2 hidden w-px bg-border-subtle sm:block" />
          </template>

          <!-- Content Column -->
          <div class="flex-1">
            <div class="mt-1 mb-3 text-sm font-bold text-ink" :lang="currentLocale">
              {{ $t('backup.content.title') }}
            </div>
            <div class="flex flex-col gap-2.5 pl-1">
              <div class="flex items-center gap-1.5" :lang="currentLocale">
                <UiSwitch
                  v-model="collectionBackupOnlineIds"
                  :label="$t('backup.collections.onlineIds')"
                />
                <UiTooltip :text="$t('backup.content.onlineIdsPending')">
                  <span class="inline-flex cursor-pointer text-ink-muted hover:text-ink-2" @click.stop>
                    <AppIcon icon="$helpCircleOutline" :size="15" />
                  </span>
                </UiTooltip>
              </div>
              <div class="flex items-center gap-1.5" :lang="currentLocale">
                <UiSwitch
                  v-model="collectionBackupLocalBeatmaps"
                  :label="$t('backup.collections.localBeatmaps')"
                />
                <UiTooltip :text="$t('backup.content.localBeatmapsPending')">
                  <span class="inline-flex cursor-pointer text-ink-muted hover:text-ink-2" @click.stop>
                    <AppIcon icon="$helpCircleOutline" :size="15" />
                  </span>
                </UiTooltip>
              </div>
            </div>
          </div>
        </div>

        <hr class="my-4 border-border-subtle" />
      </template>

      <!-- Read Error Alerts -->
      <div v-if="visibleReadErrors.stable || visibleReadErrors.lazer" class="mb-3 space-y-2">
        <UiAlert
          v-if="visibleReadErrors.stable"
          variant="warning"
          :lang="currentLocale"
        >
          {{
            $t('backup.collection.errors.stableReadFailed', {
              error: visibleReadErrors.stable
            })
          }}
        </UiAlert>
        <UiAlert
          v-if="visibleReadErrors.lazer"
          variant="warning"
          :lang="currentLocale"
        >
          {{
            $t('backup.collection.errors.lazerReadFailed', { error: visibleReadErrors.lazer })
          }}
        </UiAlert>
      </div>

      <!-- Controls Row & Status Metrics Bar (only shown when collections exist or syncing) -->
      <template
        v-if="
          collections.length > 0 ||
          isTableBusy ||
          syncStatus.resolved > 0 ||
          syncStatus.pending > 0 ||
          syncStatus.notFound > 0 ||
          syncStatus.missingLocal > 0
        "
      >
        <div class="mb-2 flex flex-col items-start justify-between gap-2 sm:flex-row sm:items-center">
          <UiSwitch
            v-if="canMergeCollections"
            v-model="mergeCollectionNames"
            size="sm"
            :label="$t('backup.collection.mergeByName')"
            :lang="currentLocale"
            class="pl-1"
          />
          <div v-else class="flex-1" />

          <UiTooltip :text="$t('backup.collection.syncTooltip')">
            <span class="inline-flex">
              <UiButton
                variant="tonal"
                size="sm"
                class="font-semibold tracking-wide"
                :loading="isSyncing"
                :disabled="!canTriggerSync"
                @click="$emit('sync-missing')"
              >
                {{
                  isSyncCoolingDown
                    ? `${$t('backup.collection.syncNow')} (${syncCooldownRemainingSeconds}${$t('backup.collection.secondsShort')})`
                    : $t('backup.collection.syncNow')
                }}
              </UiButton>
            </span>
          </UiTooltip>
          <UiButton
            v-if="syncStatus.notFound > 0"
            variant="tonal"
            size="sm"
            :disabled="!canTriggerSync"
            @click="$emit('retry-not-found')"
          >
            {{ $t('backup.collection.retryNotFound') }}
          </UiButton>
        </div>
        <p v-if="isSyncCoolingDown" class="mb-2 text-sm text-ink-muted">
          {{ $t('backup.collection.rateLimitedCooldown', { seconds: syncCooldownRemainingSeconds }) }}
        </p>

        <!-- Status Metrics Bar: Placed cleanly above the table card -->
        <div class="mb-2 flex items-center justify-end px-1">
          <div class="text-[0.8125rem] tabular-nums" :lang="currentLocale">
            <span class="status-resolved">
              {{ $t('backup.collection.status.resolved') }} {{ syncStatus.resolved }}
            </span>
            <span class="mx-1 text-ink-muted">·</span>
            <span class="status-pending">
              {{ $t('backup.collection.status.pending') }} {{ syncStatus.pending }}
            </span>
            <span class="mx-1 text-ink-muted">·</span>
            <span class="status-not-found">
              {{ $t('backup.collection.status.notFound') }} {{ syncStatus.notFound }}
            </span>
            <span class="mx-1 text-ink-muted">·</span>
            <span class="status-missing">
              {{ $t('backup.collection.status.missingLocal') }} {{ syncStatus.missingLocal }}
            </span>
          </div>
        </div>
      </template>

      <!-- Collections Table -->
      <div
        v-if="collections.length > 0"
        class="collection-table-card relative mb-4 overflow-hidden rounded-xl border border-border-subtle bg-panel-muted/40"
      >
        <div v-if="isTableBusy" class="collection-progress-bar">
          <UiProgressBar indeterminate size="xs" tone="pink" />
        </div>
        <div class="collection-table-scroll overflow-auto">
          <table
            class="collection-table w-full border-collapse text-sm"
            :class="{ 'collection-table--loading': isTableBusy }"
          >
            <thead>
              <tr>
                <th class="checkbox-col text-center">
                  <UiCheckbox
                    class="justify-center [&>button]:mt-0"
                    :model-value="
                      isCollectionSelectionIndeterminate
                        ? 'indeterminate'
                        : allCollectionsSelected
                    "
                    @update:model-value="(val) => $emit('toggle-select-all', val === true)"
                  />
                </th>
                <th class="sortable-col text-left font-bold" @click="handleSetSort('name')">
                  {{ $t('backup.collection.table.name') }}
                  <span v-if="sortKey === 'name'" class="sort-indicator active">
                    {{ getSortIndicator('name') }}
                  </span>
                </th>
                <th class="sortable-col text-left font-bold" @click="handleSetSort('maps')">
                  {{ $t('backup.collection.table.maps') }}
                  <span v-if="sortKey === 'maps'" class="sort-indicator active">
                    {{ getSortIndicator('maps') }}
                  </span>
                </th>
                <th class="sortable-col text-left font-bold" @click="handleSetSort('source')">
                  {{ $t('backup.collection.table.source') }}
                  <span v-if="sortKey === 'source'" class="sort-indicator active">
                    {{ getSortIndicator('source') }}
                  </span>
                </th>
                <th class="text-left font-bold">{{ $t('backup.collection.table.status') }}</th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="item in sortedCollections"
                :key="item.key"
                class="border-b border-border-subtle/70 transition-colors last:border-b-0 hover:bg-panel-hover/50"
                :class="{ 'bg-accent-pink/6': selectedKeys.includes(item.key) }"
              >
                <td class="checkbox-col text-center">
                  <UiCheckbox
                    class="justify-center [&>button]:mt-0"
                    :model-value="selectedKeys.includes(item.key)"
                    @update:model-value="(val) => toggleCollectionKey(item.key, val === true)"
                  />
                </td>
                <td class="font-medium text-ink">{{ item.name }}</td>
                <td class="tabular-nums text-ink">{{ item.mapCount }}</td>
                <td>
                  <UiBadge
                    size="xs"
                    :variant="item.source === 'both' ? 'cyan' : item.source === 'stable' ? 'stable' : 'pink'"
                  >
                    {{ getSourceLabel(item.source) }}
                  </UiBadge>
                </td>
                <td class="tabular-nums">
                  <span class="status-resolved">{{ item.resolvedCount }}</span>
                  <span class="mx-2 text-ink-muted">·</span>
                  <span class="status-pending">{{ item.pendingCount }}</span>
                  <span class="mx-2 text-ink-muted">·</span>
                  <span class="status-not-found">{{ item.apiNotFoundCount }}</span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>
      <div
        v-else
        class="mb-2 flex flex-col items-center justify-center rounded-xl border border-border-subtle bg-panel-muted/35 py-8 text-center text-ink-2"
        :lang="currentLocale"
      >
        <UiSpinner v-if="isTableBusy" :size="20" class="mb-2" />
        <AppIcon v-else icon="$databaseOutline" :size="36" class="mb-2 opacity-50" />
        <span class="text-sm">
          {{ isTableBusy ? $t('backup.collection.loading') : $t('backup.collection.empty') }}
        </span>
      </div>

      <!-- Collection Backup Action & Estimate (Custom / Standalone mode only) -->
      <template v-if="!isDialogMode">
        <hr class="my-5 border-border-subtle" />

        <BackupActionCard
          :estimate-message="estimateMessage"
          :estimate-error="estimateError"
          :is-estimating="isEstimating"
          :can-export="canExport"
          :is-exporting="isExporting"
          :backup-local-beatmaps="collectionBackupLocalBeatmaps"
          :local-export-progress="localExportProgress"
          :status-message="statusMessage"
          :is-success="isSuccess"
          :current-locale="currentLocale"
          :custom-export-label="$t('backup.collections.exportButton')"
          @export="$emit('export')"
        />
      </template>
    </component>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onBeforeUnmount } from 'vue'
import AppIsland from '../common/AppIsland.vue'
import BackupActionCard from './BackupActionCard.vue'
import type { CollectionItem } from '@/composables/useBackupWorkflow'
import type { LocalExportProgress } from '@/preload/electronApiTypes'
import {
  AppIcon,
  UiAlert,
  UiBadge,
  UiButton,
  UiCheckbox,
  UiProgressBar,
  UiSpinner,
  UiClientToggle,
  UiSwitch,
  UiTooltip
} from '@/components/ui'

const props = withDefaults(
  defineProps<{
    currentLocale: string
    isStablePathValid?: boolean
  isLazerPathValid?: boolean
  modelValueStable: boolean
    modelValueLazer: boolean
    modelValueOnlineIds: boolean
    modelValueLocalBeatmaps: boolean
    modelValueMergeCollectionNames: boolean
    modelValueSelectedKeys: string[]
    collections: CollectionItem[]
    sortedCollections: CollectionItem[]
    allCollectionsSelected: boolean
    isCollectionSelectionIndeterminate: boolean
    collectionReadErrors: { stable?: string; lazer?: string }
    syncStatus: {
      pending: number
      resolved: number
      notFound: number
      failed: number
      missingLocal: number
    }
    isSyncing: boolean
    isLoadingCollections: boolean
    canTriggerSync: boolean
    isSyncCoolingDown: boolean
    syncCooldownRemainingSeconds: number
    sortKey: 'name' | 'maps' | 'source'
    getSortIndicator: (key: 'name' | 'maps' | 'source') => string
    getSourceLabel: (source: CollectionItem['source']) => string
    estimateMessage: string
    estimateError: boolean
    isEstimating: boolean
    canExport: boolean
    isExporting: boolean
    localExportProgress: LocalExportProgress
    statusMessage: string
    isSuccess: boolean
    hideSourceToggles?: boolean
    dialogMode?: boolean
  }>(),
  {
    isStablePathValid: true,
    isLazerPathValid: true,
    hideSourceToggles: false,
    dialogMode: false
  }
)

const emit = defineEmits<{
  (e: 'update:modelValueStable', val: boolean): void
  (e: 'update:modelValueLazer', val: boolean): void
  (e: 'update:modelValueOnlineIds', val: boolean): void
  (e: 'update:modelValueLocalBeatmaps', val: boolean): void
  (e: 'update:modelValueMergeCollectionNames', val: boolean): void
  (e: 'update:modelValueSelectedKeys', val: string[]): void
  (e: 'toggle-select-all', val: boolean | null): void
  (e: 'set-sort', key: 'name' | 'maps' | 'source'): void
  (e: 'sync-missing'): void
  (e: 'retry-not-found'): void
  (e: 'export'): void
}>()

const isDialogMode = computed(() => Boolean(props.dialogMode))
const isTauriRuntime = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
const visibleReadErrors = computed(() =>
  isTauriRuntime ? props.collectionReadErrors : {}
)

const stableBackup = computed({
  get: () => props.modelValueStable,
  set: (val) => emit('update:modelValueStable', val)
})

const lazerBackup = computed({
  get: () => props.modelValueLazer,
  set: (val) => emit('update:modelValueLazer', val)
})

const collectionBackupOnlineIds = computed({
  get: () => props.modelValueOnlineIds,
  set: (val) => emit('update:modelValueOnlineIds', val)
})

const collectionBackupLocalBeatmaps = computed({
  get: () => props.modelValueLocalBeatmaps,
  set: (val) => emit('update:modelValueLocalBeatmaps', val)
})

const mergeCollectionNames = computed({
  get: () => props.modelValueMergeCollectionNames,
  set: (val) => emit('update:modelValueMergeCollectionNames', val)
})

const canMergeCollections = computed(() => Boolean(props.modelValueStable && props.modelValueLazer))

const selectedKeys = computed({
  get: () => props.modelValueSelectedKeys,
  set: (val) => emit('update:modelValueSelectedKeys', val)
})

const toggleCollectionKey = (key: string, checked: boolean): void => {
  const next = new Set(selectedKeys.value)
  if (checked) {
    next.add(key)
  } else {
    next.delete(key)
  }
  selectedKeys.value = Array.from(next)
}

const isSorting = ref(false)
let sortTimer: ReturnType<typeof setTimeout> | null = null

const handleSetSort = (key: 'name' | 'maps' | 'source'): void => {
  if (sortTimer) {
    clearTimeout(sortTimer)
  }
  isSorting.value = true
  emit('set-sort', key)
  sortTimer = setTimeout(() => {
    isSorting.value = false
  }, 180)
}

onBeforeUnmount(() => {
  if (sortTimer) {
    clearTimeout(sortTimer)
  }
})

const isTableBusy = computed(() =>
  Boolean(props.isSyncing || props.isLoadingCollections || isSorting.value)
)
</script>

<style scoped>
.collection-progress-bar {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  z-index: 10;
}

.collection-table tbody {
  transition:
    opacity 0.25s cubic-bezier(0.4, 0, 0.2, 1),
    filter 0.25s ease;
}

.collection-table--loading tbody {
  opacity: 0.38;
  filter: blur(0.5px);
  pointer-events: none;
}

.collection-table-scroll {
  max-height: 280px;
  max-width: 100%;
  scrollbar-width: thin;
}

.collection-table th,
.collection-table td {
  padding: 6px 12px;
}

.collection-table thead th {
  position: sticky;
  top: 0;
  z-index: 2;
  height: 36px;
  background-color: var(--color-panel-muted);
  box-shadow: inset 0 -1px 0 var(--color-border-subtle);
  color: var(--color-ink);
  user-select: none;
}

.checkbox-col {
  width: 48px;
  text-align: center;
}

.sortable-col {
  cursor: pointer;
}

.sortable-col:hover {
  color: var(--color-accent-pink);
}

.sort-indicator {
  display: inline-block;
  margin-left: 4px;
}

.sort-indicator.active {
  color: var(--color-accent-pink);
}

.status-resolved {
  color: var(--color-accent-green);
  font-weight: 600;
}

.status-pending {
  color: var(--color-warning);
  font-weight: 600;
}

.status-not-found {
  color: var(--color-ink-muted);
}

.status-missing {
  color: var(--color-danger);
  font-weight: 600;
}
</style>
