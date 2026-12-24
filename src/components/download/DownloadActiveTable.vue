<template>
  <div class="space-y-4">
    <!-- Active Downloads Section -->
    <div>
      <h4 class="mb-2 text-sm font-bold text-ink">
        {{ $t('download.manager.activeDownloads') }}
      </h4>

      <div class="overflow-hidden rounded-[0.5rem] border border-border bg-panel-muted/25">
        <div class="overflow-x-auto">
          <table class="w-full border-collapse text-left text-[0.8125rem]">
            <thead class="border-b border-border bg-panel-muted/65 text-xs font-semibold text-ink-2 select-none">
              <tr>
                <th class="w-[88px] px-3 py-2.5 text-center">{{ $t('download.manager.table.status') }}</th>
                <th class="min-w-[180px] px-3 py-2.5">{{ $t('download.manager.table.filename') }}</th>
                <th class="w-[104px] px-3 py-2.5">{{ $t('download.manager.table.speed') }}</th>
                <th class="w-[164px] px-3 py-2.5">{{ $t('download.manager.table.progress') }}</th>
                <th class="w-[96px] px-3 py-2.5 text-right">{{ $t('download.manager.table.remaining') }}</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-border-subtle">
              <tr
                v-for="file in visibleDownloadingFiles"
                :key="file.id"
                class="transition-colors hover:bg-panel-hover"
              >
                <td class="px-3 py-2 text-center">
                  <UiTooltip :text="getStatusText(file.status)" side="top">
                    <span class="inline-flex items-center justify-center">
                      <AppIcon
                        :icon="getStatusIcon(file.status)"
                        :size="17"
                        :class="getStatusIconClass(file.status)"
                      />
                    </span>
                  </UiTooltip>
                </td>
                <td class="max-w-[340px] px-3 py-2 font-medium text-ink">
                  <div class="flex min-w-0 items-center gap-2">
                    <UiBadge
                      v-if="file.assignedMirror || file.mirror?.name"
                      variant="cyan"
                      size="xs"
                      class="shrink-0 font-bold"
                    >
                      {{ file.assignedMirror || file.mirror?.name }}
                    </UiBadge>
                    <span class="truncate">{{ getDownloadFileName(file) }}</span>
                  </div>
                </td>
                <td class="px-3 py-2 font-mono text-[12px] font-semibold text-accent-cyan tabular-nums">
                  {{ formatSpeed(file.speed) }}
                </td>
                <td class="px-3 py-2">
                  <UiProgressBar
                    :model-value="file.progress"
                    :paused="isPaused"
                    striped
                    size="sm"
                  />
                </td>
                <td class="px-3 py-2 text-right text-ink-muted tabular-nums">
                  {{ formatTime(file.remainingTime) }}
                </td>
              </tr>

              <tr v-if="visibleDownloadingFiles.length === 0">
                <td colspan="5" class="px-4 py-5 text-center text-[13px] text-ink-muted">
                  <span
                    v-if="isPaused"
                    class="inline-flex items-center gap-1.5 font-medium text-warning"
                  >
                    <AppIcon icon="$pause" :size="16" />
                    {{ $t('download.manager.queuePaused') }}
                  </span>
                  <span v-else>
                    {{ $t('download.manager.noActiveDownloads') }}
                  </span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>
    </div>

    <!-- Completed Files Collapsible Drawer -->
    <div>
      <button
        type="button"
        :aria-expanded="showCompleted"
        class="flex w-full cursor-pointer items-center justify-between rounded-xl border border-border bg-panel-muted/45 px-3.5 py-2.5 text-ink transition-colors hover:bg-panel-hover focus-visible:outline-2 focus-visible:outline-accent-pink"
        @click="showCompleted = !showCompleted"
      >
        <span class="flex items-center gap-2">
          <AppIcon icon="$checkCircle" :size="17" class="text-accent-green" />
          <span class="text-[12.5px] font-semibold text-ink">
            {{ $t('download.manager.completedDownloads') }}
          </span>
          <UiBadge variant="green" size="xs" class="font-semibold">
            {{ completedDownloadFiles.length }}
          </UiBadge>
        </span>
        <AppIcon :icon="showCompleted ? '$chevronUp' : '$chevronDown'" :size="18" class="text-ink-2" />
      </button>

      <div v-show="showCompleted" class="mt-2">
        <div
          v-if="completedDownloadFiles.length > 0"
          class="overflow-hidden rounded-xl border border-border bg-panel-muted/25"
        >
          <div class="flex items-center border-b border-border bg-panel-muted/65 px-4 py-2 text-[11.5px] font-semibold text-ink-2 select-none">
            <span class="w-[90px] shrink-0">{{ $t('download.manager.table.id') }}</span>
            <span class="min-w-[160px] flex-1 pr-3">{{ $t('download.manager.table.beatmapName') }}</span>
            <span class="w-[70px] shrink-0 text-center">{{ $t('download.manager.table.actions') }}</span>
          </div>

          <div class="max-h-[300px] divide-y divide-border-subtle overflow-y-auto">
            <div
              v-for="item in completedDownloadFiles"
              :key="item.id"
              class="flex items-center px-4 py-2 text-[12.5px] transition-colors hover:bg-panel-hover"
            >
              <div class="w-[90px] shrink-0 whitespace-nowrap tabular-nums">
                <a
                  v-if="item.beatmapsetId"
                  :href="`https://osu.ppy.sh/beatmapsets/${item.beatmapsetId}`"
                  target="_blank"
                  rel="noopener noreferrer"
                  class="font-semibold text-accent-cyan hover:underline"
                  :title="`https://osu.ppy.sh/beatmapsets/${item.beatmapsetId}`"
                >
                  {{ item.beatmapsetId }}
                </a>
                <span v-else class="text-ink-muted">-</span>
              </div>

              <div
                class="flex min-w-[160px] flex-1 items-center gap-2 truncate pr-3 font-medium text-ink"
                :title="getBeatmapDisplayName(item)"
              >
                <UiBadge
                  v-if="item.lastUsedMirror || item.assignedMirror || item.mirror?.name"
                  variant="pink"
                  size="xs"
                  class="shrink-0"
                >
                  {{ item.lastUsedMirror || item.assignedMirror || item.mirror?.name }}
                </UiBadge>
                <span class="truncate">{{ getBeatmapDisplayName(item) }}</span>
              </div>

              <div class="flex w-[70px] shrink-0 items-center justify-center">
                <UiTooltip
                  v-if="item.filePath"
                  :text="$t('download.manager.table.openFolder')"
                  side="top"
                >
                  <UiButton
                    variant="ghost"
                    size="xs"
                    icon-only
                    icon="$folderOpen"
                    :aria-label="$t('download.manager.table.openFolder')"
                    @click="openContainingFolder(item.filePath)"
                  />
                </UiTooltip>
              </div>
            </div>
          </div>
        </div>

        <div v-else class="rounded-xl border border-border-subtle bg-panel-muted/20 py-4 text-center text-[13px] text-ink-muted">
          {{ $t('download.manager.noCompletedDownloads') }}
        </div>
      </div>
    </div>

    <!-- Failed Files Collapsible Drawer -->
    <div v-if="failedDownloadFiles && failedDownloadFiles.length > 0">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <button
          type="button"
          :aria-expanded="showFailed"
          class="flex min-w-0 flex-1 cursor-pointer items-center justify-between rounded-xl border border-danger/30 bg-danger-soft/50 px-3.5 py-2.5 text-ink transition-colors hover:bg-danger-soft focus-visible:outline-2 focus-visible:outline-accent-pink"
          @click="showFailed = !showFailed"
        >
          <span class="flex items-center gap-2">
            <AppIcon icon="$alertCircle" :size="17" class="text-danger" />
            <span class="text-[12.5px] font-semibold text-danger">
              {{ $t('download.manager.failedDownloads') }}
            </span>
            <UiBadge variant="danger" size="xs" class="font-semibold">
              {{ failedDownloadFiles.length }}
            </UiBadge>
          </span>
          <AppIcon :icon="showFailed ? '$chevronUp' : '$chevronDown'" :size="18" class="text-danger" />
        </button>

        <div class="flex shrink-0 items-center gap-2">
          <UiButton
            variant="tonal"
            size="sm"
            prepend-icon="$refresh"
            :loading="isRetrying"
            @click="$emit('retry-failed')"
          >
            {{ $t('download.manager.retryFailed') }}
          </UiButton>
          <UiButton
            variant="outline"
            size="sm"
            prepend-icon="$contentSaveOutline"
            :loading="isExportingFailed"
            @click="$emit('export-failed-backup')"
          >
            {{ $t('download.manager.exportFailed') }}
          </UiButton>
        </div>
      </div>

      <div v-show="showFailed" class="mt-2">
        <div class="overflow-hidden rounded-xl border border-border bg-panel-muted/25">
          <div class="flex items-center border-b border-border bg-panel-muted/65 px-4 py-2 text-[11.5px] font-semibold text-ink-2 select-none">
            <span class="w-[90px] shrink-0">{{ $t('download.manager.table.id') }}</span>
            <span class="min-w-[160px] flex-1 pr-3">{{ $t('download.manager.table.beatmapName') }}</span>
            <span class="min-w-[180px] shrink-0 text-right">{{ $t('download.manager.table.reason') }}</span>
          </div>

          <div class="max-h-[250px] divide-y divide-border-subtle overflow-y-auto">
            <div
              v-for="item in failedDownloadFiles"
              :key="item.id"
              class="flex items-center px-4 py-2 text-[12.5px] transition-colors hover:bg-danger-soft/25"
            >
              <div class="w-[90px] shrink-0 whitespace-nowrap tabular-nums">
                <a
                  v-if="item.beatmapsetId"
                  :href="`https://osu.ppy.sh/beatmapsets/${item.beatmapsetId}`"
                  target="_blank"
                  rel="noopener noreferrer"
                  class="font-semibold text-accent-cyan hover:underline"
                  :title="`https://osu.ppy.sh/beatmapsets/${item.beatmapsetId}`"
                >
                  {{ item.beatmapsetId }}
                </a>
                <span v-else class="text-ink-muted">-</span>
              </div>

              <div
                class="min-w-[160px] flex-1 truncate pr-3 font-medium text-ink"
                :title="getBeatmapDisplayName(item)"
              >
                {{ getBeatmapDisplayName(item) }}
              </div>

              <div class="min-w-[180px] shrink-0 truncate text-right font-medium text-danger">
                {{ formatFailedReason(item.error) }}
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { AppIcon, UiBadge, UiButton, UiProgressBar, UiTooltip } from '@/components/ui';
import type { DownloadTask } from '@/preload/electronApiTypes';
import { parseTitleFromFileName } from '@/utils/beatmapTitle';

const { t } = useI18n();

const props = defineProps<{
  visibleDownloadingFiles: DownloadTask[];
  completedDownloadFiles: DownloadTask[];
  failedDownloadFiles?: DownloadTask[];
  modelValueShowCompleted: boolean;
  modelValueShowFailed?: boolean;
  isPaused?: boolean;
  isRetrying?: boolean;
  isExportingFailed?: boolean;
  getStatusText: (status: DownloadTask['status']) => string;
  getStatusColor: (status: DownloadTask['status']) => string;
  getStatusIcon: (status: DownloadTask['status']) => string;
  getDownloadFileName: (task: DownloadTask) => string;
  formatSpeed: (speed: number) => string;
  formatTime: (seconds: number) => string;
}>();

const emit = defineEmits<{
  (e: 'update:modelValueShowCompleted', val: boolean): void;
  (e: 'update:modelValueShowFailed', val: boolean): void;
  (e: 'retry-failed'): void;
  (e: 'export-failed-backup'): void;
}>();

const showCompleted = computed({
  get: () => props.modelValueShowCompleted,
  set: (val: boolean) => emit('update:modelValueShowCompleted', val),
});

const showFailed = computed({
  get: () => props.modelValueShowFailed ?? true,
  set: (val: boolean) => emit('update:modelValueShowFailed', val),
});

const getStatusIconClass = (status: DownloadTask['status']): string => {
  const color = props.getStatusColor(status);
  switch (color) {
    case 'primary':
      return 'text-accent-pink';
    case 'success':
      return 'text-accent-green';
    case 'error':
      return 'text-danger';
    case 'warning':
      return 'text-warning';
    case 'info':
      return 'text-accent-cyan';
    default:
      return 'text-ink-muted';
  }
};

const formatFailedReason = (rawError?: string): string => {
  if (!rawError) return t('download.manager.failedReasons.unknown');
  const lower = rawError.toLowerCase();
  if (lower.includes('404')) {
    return t('download.manager.failedReasons.notFound');
  }
  if (lower.includes('429') || lower.includes('rate limit')) {
    return t('download.manager.failedReasons.rateLimit');
  }
  if (lower.includes('timeout') || lower.includes('etimedout')) {
    return t('download.manager.failedReasons.timeout');
  }
  if (lower.includes('network') || lower.includes('econnreset') || lower.includes('fetch failed')) {
    return t('download.manager.failedReasons.network');
  }
  return rawError;
};

const getBeatmapDisplayName = (item: DownloadTask): string => {
  if (item.beatmapTitle) return item.beatmapTitle;
  const parsed = parseTitleFromFileName(item.fileName);
  if (parsed) return parsed;
  return item.fileName || item.beatmapsetId;
};

const openContainingFolder = async (filePath?: string): Promise<void> => {
  if (!filePath) return;
  try {
    await window.electronAPI.system.showItemInFolder(filePath);
  } catch (error) {
    console.error('Failed to open containing folder:', error);
  }
};
</script>
