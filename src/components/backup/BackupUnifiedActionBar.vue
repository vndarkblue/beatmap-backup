<template>
  <AppIsland card-class="backup-action-island" icon="$chartBar">
    <template #title>
      <div class="flex w-full flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <span>{{ $t('backup.unified.estimateTitle') }}</span>
          <UiSpinner v-if="isEstimating" :size="14" class="ml-1" />
        </div>
      </div>
    </template>

    <div class="backup-unified-action">
      <BackupProgressCard
        :active="isUnifiedExporting"
        :stage-text="unifiedStageText || $t('backup.exporting')"
        :percent="isLiteMode ? undefined : unifiedProgressPercent"
        :indeterminate="isLiteMode || (!isLiteMode && unifiedProgressPercent === 0)"
        :detail-text="isLiteMode ? $t('backup.unified.modeManifestDesc') : unifiedProgressItem"
        :can-cancel="!isLiteMode"
        @cancel="$emit('cancelExport')"
      />

      <UiAlert
        v-if="unifiedSuccessMessage"
        variant="success"
        closable
        class="mb-4"
        @close="$emit('clearSuccess')"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="break-words">{{ unifiedSuccessMessage }}</span>
          <UiButton
            v-if="lastExportedDir"
            size="sm"
            variant="secondary"
            prepend-icon="$folderOpen"
            @click="$emit('openFolder')"
          >
            {{ $t('backup.unified.openFolder') }}
          </UiButton>
        </div>
      </UiAlert>

      <UiAlert
        v-if="unifiedWarnings && unifiedWarnings.length > 0"
        variant="warning"
        closable
        class="mb-4"
        @close="$emit('clearWarnings')"
      >
        <div class="space-y-1 text-[0.8125rem]">
          <div class="font-semibold">
            {{ $t('backup.warnings.skippedSummary', { count: unifiedWarnings.length }) }}
          </div>
          <ul class="max-h-32 list-disc space-y-0.5 overflow-y-auto pl-4">
            <li v-for="(item, idx) in unifiedWarnings" :key="`${item.source}-${item.kind}-${idx}`">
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

      <UiAlert
        v-if="unifiedErrorMessage"
        variant="danger"
        closable
        class="mb-4"
        @close="$emit('clearError')"
      >
        {{ unifiedErrorMessage }}
      </UiAlert>

      <div class="mb-4 rounded-[0.5rem] border border-border-subtle bg-panel-muted/45 p-3.5">
        <div class="estimate-list">
          <div class="estimate-list-item" :class="{ 'estimate-list-item--disabled': !includeBeatmaps }">
            <div class="flex min-w-0 items-center gap-2 text-[0.8125rem]">
              <AppIcon icon="$playlistMusic" :size="16" class="text-ink-muted" />
              <span class="truncate font-semibold text-ink">{{ $t('restore.objects.beatmaps') }}</span>
            </div>
            <span class="estimate-val inline-flex items-center justify-end gap-1.5 truncate pl-2">
              <UiSpinner v-if="includeBeatmaps && isEstimating" :size="13" class="text-accent-pink" />
              <span v-if="includeBeatmaps && isEstimating && !estimatePayload" class="animate-pulse text-ink-muted">
                {{ $t('backup.unified.calculating') }}
              </span>
              <template v-else>{{ beatmapEstimateText }}</template>
            </span>
          </div>

          <div v-if="!isLiteMode" class="estimate-list-item" :class="{ 'estimate-list-item--disabled': !includeSkins }">
            <div class="flex min-w-0 items-center gap-2 text-[0.8125rem]">
              <AppIcon icon="$brush" :size="16" class="text-ink-muted" />
              <span class="truncate font-semibold text-ink">{{ $t('restore.objects.skins') }}</span>
            </div>
            <span class="estimate-val inline-flex items-center justify-end gap-1.5 truncate pl-2">
              <UiSpinner v-if="includeSkins && isLoadingSkins" :size="13" class="text-accent-pink" />
              <span v-if="includeSkins && isLoadingSkins" class="animate-pulse text-ink-muted">
                {{ $t('backup.unified.calculating') }}
              </span>
              <template v-else>{{ skinEstimateText }}</template>
            </span>
          </div>

          <div v-if="!isLiteMode" class="estimate-list-item" :class="{ 'estimate-list-item--disabled': !includeScores }">
            <div class="flex min-w-0 items-center gap-2 text-[0.8125rem]">
              <AppIcon icon="$play" :size="16" class="text-ink-muted" />
              <span class="truncate font-semibold text-ink">{{ $t('restore.objects.scores') }}</span>
            </div>
            <span class="estimate-val truncate pl-2">
              {{ scoresEstimateText }}
            </span>
          </div>

          <div class="estimate-list-item" :class="{ 'estimate-list-item--disabled': !includeCollections }">
            <div class="flex min-w-0 items-center gap-2 text-[0.8125rem]">
              <AppIcon icon="$starBoxMultiple" :size="16" class="text-ink-muted" />
              <span class="truncate font-semibold text-ink">{{ $t('restore.objects.collections') }}</span>
            </div>
            <span class="estimate-val truncate pl-2">
              {{ collectionsEstimateText }}
            </span>
          </div>

          <hr class="my-2 border-border-subtle" />

          <div class="estimate-total-row">
            <div class="flex min-w-0 items-center gap-2">
              <AppIcon icon="$packageVariantClosed" :size="17" class="text-ink-2" />
              <span class="estimate-total-label truncate">{{ $t('backup.unified.totalEstimatedSize') }}</span>
            </div>
            <span class="estimate-total-val inline-flex items-center justify-end gap-1.5 truncate pl-2">
              <template v-if="isEstimatingTotal">
                <UiSpinner :size="14" class="text-accent-pink" />
                <span class="animate-pulse text-xs font-semibold">{{ $t('backup.unified.calculating') }}</span>
              </template>
              <template v-else>
                {{ totalEstimatedSizeText }}
              </template>
            </span>
          </div>
        </div>
      </div>

      <UiButton
        variant="primary"
        size="lg"
        block
        :disabled="!canRunUnifiedExport || isUnifiedExporting"
        :loading="isUnifiedExporting"
        prepend-icon="$export"
        @click="$emit('startExport')"
      >
        {{ isLiteMode ? $t('backup.unified.exportManifestBtn') : $t('backup.unified.exportBundleBtn') }}
      </UiButton>
    </div>
  </AppIsland>
</template>

<script setup lang="ts">
import AppIsland from '../common/AppIsland.vue'
import BackupProgressCard from './BackupProgressCard.vue'
import { AppIcon, UiAlert, UiButton, UiSpinner } from '@/components/ui'
import type { BackupSkippedItem } from '@/bindings/tauri'
import type { ExportEstimateResult } from '@/preload/electronApiTypes'

defineProps<{
  isEstimating: boolean
  isUnifiedExporting: boolean
  unifiedStageText: string
  isLiteMode: boolean
  unifiedProgressPercent: number
  unifiedProgressItem: string
  unifiedSuccessMessage: string
  lastExportedDir: string
  unifiedErrorMessage: string
  unifiedWarnings?: BackupSkippedItem[]
  includeBeatmaps: boolean
  includeSkins: boolean
  includeScores: boolean
  includeCollections: boolean
  estimatePayload: ExportEstimateResult | null
  isLoadingSkins: boolean
  isEstimatingTotal: boolean
  beatmapEstimateText: string
  skinEstimateText: string
  scoresEstimateText: string
  collectionsEstimateText: string
  totalEstimatedSizeText: string
  canRunUnifiedExport: boolean
}>()

defineEmits<{
  cancelExport: []
  clearSuccess: []
  clearWarnings: []
  clearError: []
  openFolder: []
  startExport: []
}>()
</script>

<style scoped>
:deep(.backup-action-island) {
  width: 100% !important;
  max-width: 100% !important;
  margin: 0 !important;
}

.estimate-list {
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.estimate-list-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 6px 10px;
  border-radius: 6px;
  transition: background-color 0.15s ease, opacity 0.2s ease;
}

.estimate-list-item:hover {
  background: var(--color-panel-hover);
}

.estimate-list-item--disabled {
  opacity: 0.45;
}

.estimate-val {
  font-size: 0.875rem;
  font-weight: 500;
  color: var(--color-ink-2);
  font-variant-numeric: tabular-nums;
  letter-spacing: 0.01em;
}

.estimate-total-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 6px 10px;
  border-radius: 6px;
}

.estimate-total-label {
  font-weight: 700;
  font-size: 0.9375rem;
  color: var(--color-ink);
  letter-spacing: 0.01em;
}

.estimate-total-val {
  font-weight: 700;
  font-size: 1.0625rem;
  color: var(--color-accent-pink);
  font-variant-numeric: tabular-nums;
  letter-spacing: 0.02em;
}

@media (min-width: 1180px) {
  :deep(.backup-action-island) {
    position: sticky;
    top: 0;
    align-self: start;
    max-height: calc(100vh - 120px);
    overflow-y: auto;
    overflow-x: hidden;
    scrollbar-width: thin;
  }
}
</style>
