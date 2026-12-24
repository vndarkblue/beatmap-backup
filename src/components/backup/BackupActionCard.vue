<template>
  <div class="space-y-3">
    <!-- Estimate Information Alert -->
    <UiAlert
      v-if="estimateMessage || isEstimating"
      :variant="estimateError ? 'warning' : 'info'"
      compact
      :lang="currentLocale"
      :class="isEstimating ? 'opacity-55 transition-opacity' : ''"
    >
      {{ estimateMessage || '...' }}
    </UiAlert>

    <!-- Main Export Button -->
    <UiButton
      variant="primary"
      size="md"
      block
      prepend-icon="$export"
      :lang="currentLocale"
      :disabled="!canExport"
      :loading="isExporting"
      @click="$emit('export')"
    >
      {{ customExportLabel || $t('backup.button') }}
    </UiButton>

    <!-- Export Progress Bar -->
    <BackupProgressCard
      :active="isExporting"
      :stage-text="
        backupLocalBeatmaps && localExportProgress.total > 0
          ? $t('backup.localProgress', {
              current: localExportProgress.current,
              total: localExportProgress.total,
              percent: localExportProgress.percent,
            })
          : $t('backup.exporting')
      "
      :percent="backupLocalBeatmaps && localExportProgress.total > 0 ? localExportProgress.percent : undefined"
      :indeterminate="!backupLocalBeatmaps || localExportProgress.total === 0"
      :detail-text="backupLocalBeatmaps ? localExportProgress.currentBeatmap : $t('backup.collections.subtitle')"
      class="mt-1"
    />

    <!-- Final Result Status Message -->
    <p
      v-if="statusMessage"
      :class="[
        'text-center text-[13px] font-bold',
        isSuccess ? 'text-accent-green' : 'text-danger',
      ]"
    >
      {{ statusMessage }}
    </p>
  </div>
</template>

<script setup lang="ts">
import { UiAlert, UiButton } from '@/components/ui';
import BackupProgressCard from './BackupProgressCard.vue';
import type { LocalExportProgress } from '@/preload/electronApiTypes';

defineProps<{
  estimateMessage: string;
  estimateError: boolean;
  isEstimating: boolean;
  canExport: boolean;
  isExporting: boolean;
  backupLocalBeatmaps: boolean;
  localExportProgress: LocalExportProgress;
  statusMessage: string;
  isSuccess: boolean;
  currentLocale: string;
  customExportLabel?: string;
}>();

defineEmits<{
  (e: 'export'): void;
}>();
</script>
