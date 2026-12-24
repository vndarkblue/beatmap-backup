<template>
  <div class="flex flex-col gap-4">
    <!-- Empty Setup State when neither osu!stable nor osu!lazer is configured -->
    <AppIsland v-if="!isAnySourceConfigured" card-class="mb-0">
      <div class="flex flex-col items-center justify-center px-4 py-10 text-center">
        <div
          class="mb-4 flex h-12 w-12 items-center justify-center rounded-xl border border-border bg-panel-muted text-ink-2"
        >
          <AppIcon icon="$databaseOutline" :size="24" />
        </div>
        <h2 class="mb-2 text-lg font-semibold text-ink" :lang="currentLocale">
          {{ $t('settings.database.emptyStateTitle') }}
        </h2>
        <p class="mb-6 max-w-lg text-sm leading-relaxed text-ink-2" :lang="currentLocale">
          {{ $t('settings.database.emptyStateDesc') }}
        </p>
        <div class="flex flex-wrap items-center justify-center gap-3">
          <UiButton
            variant="primary"
            size="md"
            prepend-icon="$cogOutline"
            @click="$emit('go-to-paths')"
          >
            {{ $t('settings.database.configurePathsCta') }}
          </UiButton>
          <UiButton
            v-if="hasCachedData"
            variant="danger-tonal"
            size="md"
            prepend-icon="$restoreAlert"
            :disabled="isSyncing || isScanningSongs"
            @click="showConfirmClear = true"
          >
            {{ $t('settings.database.clearCache') }}
          </UiButton>
        </div>
      </div>
    </AppIsland>

    <template v-else>
      <!-- 1. Library Overview -->
      <AppIsland :title="$t('settings.database.overview')" icon="$chartBar" card-class="mb-0">
        <template #header-extra>
          <UiButton
            variant="tonal"
            size="xs"
            prepend-icon="$refresh"
            :loading="isSyncing"
            :disabled="isSyncing || !canSyncDatabase"
            :lang="currentLocale"
            @click="$emit('trigger-sync', 'all')"
          >
            {{ $t('settings.database.syncAll') }}
          </UiButton>
        </template>

        <!-- Unified Divided 6-KPI Strip -->
        <div class="grid grid-cols-2 overflow-hidden rounded-xl border border-border-subtle bg-panel-muted/40 sm:grid-cols-3 lg:grid-cols-6">
          <div
            v-for="(kpi, idx) in kpiItems"
            :key="kpi.key"
            :class="[
              'flex flex-col justify-between gap-1 border-border-subtle px-3.5 py-2.5',
              idx % 2 === 0 ? 'border-r' : 'border-r-0',
              idx < 4 ? 'border-b' : 'border-b-0',
              idx % 3 !== 2 ? 'sm:border-r' : 'sm:border-r-0',
              idx < 3 ? 'sm:border-b' : 'sm:border-b-0',
              idx < 5 ? 'lg:border-r' : 'lg:border-r-0',
              'lg:border-b-0',
            ]"
          >
            <div class="flex items-center justify-between gap-1.5">
              <span class="truncate text-xs font-medium text-ink-muted">{{ kpi.label }}</span>
              <AppIcon :icon="kpi.icon" :size="16" :class="['shrink-0', kpi.iconClass]" />
            </div>
            <div class="flex items-baseline gap-1 text-xl font-bold tracking-tight text-ink tabular-nums">
              <span>{{ kpi.value }}</span>
              <span v-if="kpi.suffix" class="text-xs font-normal text-ink-muted">
                {{ kpi.suffix }}
              </span>
            </div>
          </div>
        </div>

        <template v-if="modeTotals.total > 0">
          <div class="my-4 h-px bg-border-subtle" />

          <!-- Game Modes Breakdown -->
          <section>
            <div class="mb-2.5 flex items-center justify-between gap-2">
              <h3 class="text-sm font-semibold text-ink">
                {{ $t('settings.database.modes') }}
              </h3>
              <span class="text-[0.8125rem] text-ink-muted tabular-nums">
                {{ $t('settings.database.beatmapsCount', { count: modeTotals.total.toLocaleString() }) }}
              </span>
            </div>

            <div class="mode-bar-track mb-3">
              <div
                v-if="modeTotals.osu > 0"
                class="mode-bar-segment segment-osu"
                :style="{ width: `${modeTotals.osu}%` }"
                :title="`${$t('settings.database.standard')}: ${modeCounts.osu.toLocaleString()} (${modeTotals.osu}%)`"
              />
              <div
                v-if="modeTotals.taiko > 0"
                class="mode-bar-segment segment-taiko"
                :style="{ width: `${modeTotals.taiko}%` }"
                :title="`${$t('settings.database.taiko')}: ${modeCounts.taiko.toLocaleString()} (${modeTotals.taiko}%)`"
              />
              <div
                v-if="modeTotals.catch > 0"
                class="mode-bar-segment segment-catch"
                :style="{ width: `${modeTotals.catch}%` }"
                :title="`${$t('settings.database.catch')}: ${modeCounts.catch.toLocaleString()} (${modeTotals.catch}%)`"
              />
              <div
                v-if="modeTotals.mania > 0"
                class="mode-bar-segment segment-mania"
                :style="{ width: `${modeTotals.mania}%` }"
                :title="`${$t('settings.database.mania')}: ${modeCounts.mania.toLocaleString()} (${modeTotals.mania}%)`"
              />
            </div>

            <div class="flex flex-wrap gap-2">
              <span class="mode-legend-pill">
                <span class="mode-dot segment-osu" />
                <span>{{ $t('settings.database.standard') }}:</span>
                <strong class="tabular-nums">{{ modeCounts.osu.toLocaleString() }}</strong>
                <span class="text-ink-muted tabular-nums">({{ modeTotals.osu }}%)</span>
              </span>
              <span class="mode-legend-pill">
                <span class="mode-dot segment-taiko" />
                <span>{{ $t('settings.database.taiko') }}:</span>
                <strong class="tabular-nums">{{ modeCounts.taiko.toLocaleString() }}</strong>
                <span class="text-ink-muted tabular-nums">({{ modeTotals.taiko }}%)</span>
              </span>
              <span class="mode-legend-pill">
                <span class="mode-dot segment-catch" />
                <span>{{ $t('settings.database.catch') }}:</span>
                <strong class="tabular-nums">{{ modeCounts.catch.toLocaleString() }}</strong>
                <span class="text-ink-muted tabular-nums">({{ modeTotals.catch }}%)</span>
              </span>
              <span class="mode-legend-pill">
                <span class="mode-dot segment-mania" />
                <span>{{ $t('settings.database.mania') }}:</span>
                <strong class="tabular-nums">{{ modeCounts.mania.toLocaleString() }}</strong>
                <span class="text-ink-muted tabular-nums">({{ modeTotals.mania }}%)</span>
              </span>
            </div>
          </section>

          <div class="my-4 h-px bg-border-subtle" />

          <!-- Status Distribution -->
          <section>
            <h4 class="mb-2 text-[0.8125rem] font-semibold text-ink">
              {{ $t('settings.database.statusBreakdown') }}
            </h4>
            <div class="flex flex-wrap gap-2">
              <UiBadge variant="neutral" size="xs">
                <span class="h-1.5 w-1.5 rounded-full bg-accent-cyan" aria-hidden="true" />
                {{ $t('settings.database.ranked') }}: {{ statusCounts.ranked.toLocaleString() }}
              </UiBadge>
              <UiBadge v-if="statusCounts.qualified > 0" variant="neutral" size="xs">
                <span class="h-1.5 w-1.5 rounded-full bg-accent-green" aria-hidden="true" />
                {{ $t('settings.database.qualified') }}: {{ statusCounts.qualified.toLocaleString() }}
              </UiBadge>
              <UiBadge variant="neutral" size="xs">
                <span class="h-1.5 w-1.5 rounded-full bg-accent-pink" aria-hidden="true" />
                {{ $t('settings.database.loved') }}: {{ statusCounts.loved.toLocaleString() }}
              </UiBadge>
              <UiBadge variant="neutral" size="xs">
                <span class="h-1.5 w-1.5 rounded-full bg-ink-muted" aria-hidden="true" />
                {{ $t('settings.database.unranked') }}: {{ statusCounts.unranked.toLocaleString() }}
              </UiBadge>
            </div>
          </section>
        </template>

        <p
          v-else
          class="mt-3.5 flex items-center gap-2 text-[0.8125rem] text-ink-muted"
          :lang="currentLocale"
        >
          <AppIcon icon="$informationOutline" :size="16" class="shrink-0" />
          <span>{{ $t('settings.database.syncHint') }}</span>
        </p>
      </AppIsland>

      <!-- Active Sync / Scan Feedback Strip -->
      <div
        v-if="isSyncing || isScanningSongs || syncMessage"
        class="space-y-2 rounded-xl border border-border-subtle bg-panel px-4 py-3"
      >
        <UiProgressBar
          v-if="isSyncing || isScanningSongs"
          indeterminate
          size="sm"
        />

        <p
          v-if="syncMessage"
          :class="[
            'text-[0.8125rem] font-medium',
            syncMessageIsError ? 'text-danger' : 'text-ink-muted',
          ]"
          :lang="currentLocale"
        >
          {{ syncMessage }}
        </p>
      </div>

      <!-- 2. Game Clients & Sources -->
      <AppIsland :title="$t('settings.database.sources')" icon="$databaseOutline" card-class="mb-0">
        <div class="grid grid-cols-1 gap-5 md:grid-cols-2 md:gap-0">
          <!-- Stable Column -->
          <div class="flex flex-col md:pr-5">
            <div class="mb-3 flex items-center justify-between gap-2">
              <span class="text-[0.9375rem] font-bold text-ink">
                {{ $t('settings.database.stable') }}
              </span>
              <UiBadge :variant="statusToBadgeVariant(stableStatus.colorClass)" size="xs">
                {{ $t(stableStatus.key) }}
              </UiBadge>
            </div>

            <template v-if="hasStableConfigured">
              <dl class="mb-4 flex-1 divide-y divide-border-subtle/70 text-[0.8125rem]">
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.filePath') }}:</dt>
                  <dd
                    class="min-w-0 truncate font-mono text-ink"
                    :title="databaseStatus?.stable.filePath || 'osu!.db'"
                  >
                    {{ databaseStatus?.stable.filePath ? getFileName(databaseStatus.stable.filePath) : 'osu!.db' }}
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.fileSize') }}:</dt>
                  <dd class="font-medium text-ink tabular-nums">
                    {{ formatBytes(databaseStatus?.stable.fileSizeBytes) }}
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.modified') }}:</dt>
                  <dd class="font-medium text-ink tabular-nums">
                    {{ formatSyncTime(databaseStatus?.stable.lastFileMtime ?? null) }}
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.beatmapsetsPerClient') }}:</dt>
                  <dd class="font-semibold text-ink tabular-nums">
                    {{ (databaseStatus?.stable.beatmapsetCount ?? 0).toLocaleString() }}
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.beatmapsPerClient') }}:</dt>
                  <dd class="font-semibold text-ink tabular-nums">
                    {{ (databaseStatus?.stable.beatmapCount ?? 0).toLocaleString() }}
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.skinsPerClient') }}:</dt>
                  <dd class="font-semibold text-ink tabular-nums">
                    {{ (databaseStatus?.stable.skinCount ?? 0).toLocaleString() }}
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">
                    {{ $t('settings.database.scoresPerClient') }} / {{ $t('settings.database.replaysPerClient') }}:
                  </dt>
                  <dd class="font-semibold text-ink tabular-nums">
                    {{ (databaseStatus?.stable.scoreCount ?? 0).toLocaleString() }}
                    <span class="font-normal text-ink-muted">
                      ({{ (databaseStatus?.stable.replayCount ?? 0).toLocaleString() }} .osr)
                    </span>
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.collectionsPerClient') }}:</dt>
                  <dd class="font-semibold text-ink tabular-nums">
                    {{ (databaseStatus?.stable.collectionCount ?? 0).toLocaleString() }}
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.lastSync') }}:</dt>
                  <dd class="font-medium text-ink tabular-nums">
                    {{ formatSyncTime(databaseStatus?.stable.lastSyncAt ?? null) }}
                  </dd>
                </div>
              </dl>

              <UiButton
                variant="outline"
                size="sm"
                block
                :loading="isSyncing"
                :disabled="isSyncing || !databaseStatus?.stable.configured"
                @click="$emit('trigger-sync', 'stable')"
              >
                {{ $t('settings.database.syncStable') }}
              </UiButton>
            </template>

            <div
              v-else
              class="flex flex-1 flex-col items-start justify-between gap-4 rounded-lg border border-dashed border-border bg-panel-muted/35 p-4"
            >
              <p class="text-[0.8125rem] leading-relaxed text-ink-2" :lang="currentLocale">
                {{ $t('settings.database.sourceNotConfiguredDesc') }}
              </p>
              <UiButton
                variant="outline"
                size="sm"
                prepend-icon="$cogOutline"
                @click="$emit('go-to-paths')"
              >
                {{ $t('settings.database.configurePathsCta') }}
              </UiButton>
            </div>
          </div>

          <!-- Lazer Column -->
          <div class="flex flex-col border-t border-border-subtle pt-5 md:border-t-0 md:border-l md:pt-0 md:pl-5">
            <div class="mb-3 flex items-center justify-between gap-2">
              <div class="flex items-center gap-1.5">
                <span class="text-[0.9375rem] font-bold text-ink">
                  {{ $t('settings.database.lazer') }}
                </span>
                <UiTooltip :text="$t('settings.database.lazerReadOnlyNotice')" side="top">
                  <button
                    type="button"
                    :aria-label="$t('settings.database.lazerReadOnlyNotice')"
                    class="inline-flex h-5 w-5 cursor-help items-center justify-center rounded-full text-accent-cyan hover:bg-panel-hover focus-visible:outline-2 focus-visible:outline-accent-pink"
                  >
                    <AppIcon icon="$shieldCheckOutline" :size="16" />
                  </button>
                </UiTooltip>
              </div>
              <UiBadge :variant="statusToBadgeVariant(lazerStatus.colorClass)" size="xs">
                {{ $t(lazerStatus.key) }}
              </UiBadge>
            </div>

            <template v-if="hasLazerConfigured">
              <dl class="mb-4 flex-1 divide-y divide-border-subtle/70 text-[0.8125rem]">
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.filePath') }}:</dt>
                  <dd
                    class="min-w-0 truncate font-mono text-ink"
                    :title="databaseStatus?.lazer.filePath || 'client.realm'"
                  >
                    {{ databaseStatus?.lazer.filePath ? getFileName(databaseStatus.lazer.filePath) : 'client.realm' }}
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.fileSize') }}:</dt>
                  <dd class="font-medium text-ink tabular-nums">
                    {{ formatBytes(databaseStatus?.lazer.fileSizeBytes) }}
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.modified') }}:</dt>
                  <dd class="font-medium text-ink tabular-nums">
                    {{ formatSyncTime(databaseStatus?.lazer.lastFileMtime ?? null) }}
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.beatmapsetsPerClient') }}:</dt>
                  <dd class="font-semibold text-ink tabular-nums">
                    {{ (databaseStatus?.lazer.beatmapsetCount ?? 0).toLocaleString() }}
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.beatmapsPerClient') }}:</dt>
                  <dd class="font-semibold text-ink tabular-nums">
                    {{ (databaseStatus?.lazer.beatmapCount ?? 0).toLocaleString() }}
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.skinsPerClient') }}:</dt>
                  <dd class="font-semibold text-ink tabular-nums">
                    {{ (databaseStatus?.lazer.skinCount ?? 0).toLocaleString() }}
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">
                    {{ $t('settings.database.scoresPerClient') }} / {{ $t('settings.database.replaysPerClient') }}:
                  </dt>
                  <dd class="font-semibold text-ink tabular-nums">
                    {{ (databaseStatus?.lazer.scoreCount ?? 0).toLocaleString() }}
                    <span class="font-normal text-ink-muted">
                      ({{ (databaseStatus?.lazer.replayCount ?? 0).toLocaleString() }} .osr)
                    </span>
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.collectionsPerClient') }}:</dt>
                  <dd class="font-semibold text-ink tabular-nums">
                    {{ (databaseStatus?.lazer.collectionCount ?? 0).toLocaleString() }}
                  </dd>
                </div>
                <div class="flex items-center justify-between gap-2 py-1">
                  <dt class="text-ink-muted">{{ $t('settings.database.lastSync') }}:</dt>
                  <dd class="font-medium text-ink tabular-nums">
                    {{ formatSyncTime(databaseStatus?.lazer.lastSyncAt ?? null) }}
                  </dd>
                </div>
              </dl>

              <UiButton
                variant="outline"
                size="sm"
                block
                :loading="isSyncing"
                :disabled="isSyncing || !databaseStatus?.lazer.configured"
                @click="$emit('trigger-sync', 'lazer')"
              >
                {{ $t('settings.database.syncLazer') }}
              </UiButton>
            </template>

            <div
              v-else
              class="flex flex-1 flex-col items-start justify-between gap-4 rounded-lg border border-dashed border-border bg-panel-muted/35 p-4"
            >
              <p class="text-[0.8125rem] leading-relaxed text-ink-2" :lang="currentLocale">
                {{ $t('settings.database.sourceNotConfiguredDesc') }}
              </p>
              <UiButton
                variant="outline"
                size="sm"
                prepend-icon="$cogOutline"
                @click="$emit('go-to-paths')"
              >
                {{ $t('settings.database.configurePathsCta') }}
              </UiButton>
            </div>
          </div>
        </div>
      </AppIsland>

      <!-- 3. Database Maintenance -->
      <AppIsland :title="$t('settings.database.maintenance')" icon="$wrench" card-class="mb-0">
        <div class="divide-y divide-border-subtle">
          <div
            v-if="hasStableConfigured"
            class="flex flex-wrap items-center justify-between gap-3 pb-3.5"
          >
            <div class="min-w-0 flex-1 space-y-0.5">
              <p class="text-sm font-semibold text-ink" :lang="currentLocale">
                {{ $t('settings.database.scanSongs') }}
              </p>
              <p class="text-[0.8125rem] text-ink-muted" :lang="currentLocale">
                {{ $t('settings.database.scanSongsDesc') }}
              </p>
            </div>
            <UiButton
              variant="outline"
              size="sm"
              prepend-icon="$folderSearch"
              :loading="isScanningSongs"
              :disabled="isSyncing || isScanningSongs || !databaseStatus?.stable.configured"
              @click="$emit('scan-songs')"
            >
              {{ $t('settings.database.scanSongs') }}
            </UiButton>
          </div>

          <div
            :class="[
              'flex flex-wrap items-center justify-between gap-3',
              hasStableConfigured ? 'pt-3.5' : '',
            ]"
          >
            <div class="min-w-0 flex-1 space-y-0.5">
              <p class="text-sm font-semibold text-ink" :lang="currentLocale">
                {{ $t('settings.database.clearCache') }}
              </p>
              <p class="text-[0.8125rem] text-ink-muted" :lang="currentLocale">
                {{ $t('settings.database.clearCacheDesc') }}
              </p>
            </div>
            <UiButton
              variant="danger-tonal"
              size="sm"
              prepend-icon="$restoreAlert"
              :disabled="isSyncing || isScanningSongs"
              @click="showConfirmClear = true"
            >
              {{ $t('settings.database.clearCache') }}
            </UiButton>
          </div>
        </div>
      </AppIsland>
    </template>

    <UiDialog
      v-model:open="showConfirmClear"
      :title="$t('settings.database.clearCache')"
      :description="$t('settings.database.confirmClear')"
      icon="$restoreAlert"
      icon-variant="danger"
      size="sm"
      :close-label="$t('settings.reset.cancel')"
    >
      <template #footer>
        <UiButton variant="ghost" size="sm" @click="showConfirmClear = false">
          {{ $t('settings.reset.cancel') }}
        </UiButton>
        <UiButton variant="danger" size="sm" @click="confirmClearAction">
          {{ $t('settings.database.clearCache') }}
        </UiButton>
      </template>
    </UiDialog>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import AppIsland from '../common/AppIsland.vue';
import {
  AppIcon,
  UiBadge,
  UiButton,
  UiDialog,
  UiProgressBar,
  UiTooltip,
} from '@/components/ui';
import type { UiBadgeVariant } from '@/components/ui/UiBadge.vue';
import type { DatabaseStatus } from '@/preload/electronApiTypes';

const props = defineProps<{
  databaseStatus: DatabaseStatus | null;
  stableStatus: { key: string; colorClass: string };
  lazerStatus: { key: string; colorClass: string };
  isStableConfigured?: boolean;
  isLazerConfigured?: boolean;
  formatSyncTime: (date: number | null) => string;
  isSyncing: boolean;
  isScanningSongs?: boolean;
  syncMessage: string;
  syncMessageIsError: boolean;
  canSyncDatabase: boolean;
  currentLocale: string;
}>();

const emit = defineEmits<{
  (e: 'trigger-sync', source?: 'all' | 'stable' | 'lazer'): void;
  (e: 'scan-songs'): void;
  (e: 'clear-cache'): void;
  (e: 'go-to-paths'): void;
}>();

const { t } = useI18n();
const showConfirmClear = ref(false);

const hasStableConfigured = computed(
  () => Boolean(props.isStableConfigured || props.databaseStatus?.stable.configured),
);
const hasLazerConfigured = computed(
  () => Boolean(props.isLazerConfigured || props.databaseStatus?.lazer.configured),
);
const isAnySourceConfigured = computed(
  () => hasStableConfigured.value || hasLazerConfigured.value,
);
const hasCachedData = computed(
  () =>
    (props.databaseStatus?.totals.beatmaps ?? 0) > 0 ||
    (props.databaseStatus?.totals.databaseSizeBytes ?? 0) > 0,
);

const confirmClearAction = () => {
  showConfirmClear.value = false;
  emit('clear-cache');
};

const getFileName = (path?: string | null): string => {
  if (!path) return '';
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
};

const formatBytes = (bytes?: number | null): string => {
  if (!bytes || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB'];
  let size = bytes;
  let unitIndex = 0;
  while (size >= 1024 && unitIndex < units.length - 1) {
    size /= 1024;
    unitIndex++;
  }
  return `${size.toFixed(unitIndex === 0 ? 0 : 1)} ${units[unitIndex]}`;
};

const statusToBadgeVariant = (colorClass: string): UiBadgeVariant => {
  if (colorClass === 'text-success') return 'green';
  if (colorClass === 'text-warning') return 'warning';
  if (colorClass === 'text-error') return 'danger';
  return 'neutral';
};

const kpiItems = computed(() => [
  {
    key: 'sets',
    label: t('settings.database.beatmapsetsLabel'),
    value: (props.databaseStatus?.totals.beatmapsets ?? 0).toLocaleString(),
    icon: '$musicBoxMultiple',
    iconClass: 'text-ink-muted',
  },
  {
    key: 'maps',
    label: t('settings.database.beatmapsLabel'),
    value: (props.databaseStatus?.totals.beatmaps ?? 0).toLocaleString(),
    icon: '$musicNote',
    iconClass: 'text-ink-muted',
  },
  {
    key: 'skins',
    label: t('settings.database.skins'),
    value: (props.databaseStatus?.totals.skins ?? 0).toLocaleString(),
    icon: '$palette',
    iconClass: 'text-ink-muted',
  },
  {
    key: 'scores',
    label: `${t('settings.database.scores')} / ${t('settings.database.replays')}`,
    value: (props.databaseStatus?.totals.scores ?? 0).toLocaleString(),
    suffix: `(${(props.databaseStatus?.totals.replays ?? 0).toLocaleString()})`,
    icon: '$trophy',
    iconClass: 'text-ink-muted',
  },
  {
    key: 'collections',
    label: t('settings.database.collections'),
    value: (props.databaseStatus?.totals.collections ?? 0).toLocaleString(),
    icon: '$playlistMusic',
    iconClass: 'text-ink-muted',
  },
  {
    key: 'cacheSize',
    label: t('settings.database.cacheSize'),
    value: formatBytes(props.databaseStatus?.totals.databaseSizeBytes),
    icon: '$databaseOutline',
    iconClass: 'text-ink-muted',
  },
]);

const modeCounts = computed(() => {
  const mb = props.databaseStatus?.modesBreakdown;
  return {
    osu: mb?.osu ?? 0,
    taiko: mb?.taiko ?? 0,
    catch: mb?.catch ?? 0,
    mania: mb?.mania ?? 0,
  };
});

const modeTotals = computed(() => {
  const c = modeCounts.value;
  const total = c.osu + c.taiko + c.catch + c.mania;
  if (total === 0) {
    return { osu: 0, taiko: 0, catch: 0, mania: 0, total: 0 };
  }
  return {
    osu: Math.round((c.osu / total) * 100),
    taiko: Math.round((c.taiko / total) * 100),
    catch: Math.round((c.catch / total) * 100),
    mania: Math.round((c.mania / total) * 100),
    total,
  };
});

const statusCounts = computed(() => {
  const mb = props.databaseStatus?.modesBreakdown;
  if (!mb) {
    return { ranked: 0, qualified: 0, loved: 0, unranked: 0 };
  }
  return {
    ranked: mb.ranked + mb.approved,
    qualified: mb.qualified,
    loved: mb.loved,
    unranked: mb.unranked + mb.pending + mb.graveyard,
  };
});
</script>

<style scoped>
.mode-bar-track {
  display: flex;
  height: 8px;
  width: 100%;
  overflow: hidden;
  border-radius: 9999px;
  background-color: var(--bg-surface-hover);
}

.mode-bar-segment {
  height: 100%;
  transition: width 0.35s ease;
}

.segment-osu {
  background-color: #ff66ab;
}

.segment-taiko {
  background-color: #ef4444;
}

.segment-catch {
  background-color: #22c55e;
}

.segment-mania {
  background-color: #8b5cf6;
}

.mode-legend-pill {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 1.75rem;
  padding: 0 0.625rem;
  border-radius: 6px;
  border: 1px solid var(--border-default);
  background-color: var(--bg-surface-muted);
  font-size: 0.8125rem;
  color: var(--text-secondary);
}

.mode-dot {
  display: inline-block;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  flex-shrink: 0;
}
</style>
