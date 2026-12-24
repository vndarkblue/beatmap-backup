<template>
  <AppIsland card-class="mb-0" icon="$backupRestore">
    <template #title>
      {{ $t('restore.inspection.title') }}
    </template>
    <template #header-extra>
      <UiButton
        variant="ghost"
        size="sm"
        prepend-icon="$refresh"
        @click="$emit('reset')"
      >
        {{ $t('restore.changeBackup') }}
      </UiButton>
    </template>

    <p class="mb-4 text-[0.8125rem] leading-relaxed text-ink-muted" :lang="currentLocale">
      {{ $t('restore.inspection.subtitle') }}
    </p>

    <!-- Backup Profile Header Banner -->
    <div class="mb-5 flex flex-col items-start justify-between gap-3 rounded-[0.5rem] border border-border bg-panel-muted/65 p-4 sm:flex-row sm:items-center">
      <div class="min-w-0 flex-1">
        <div class="text-[0.9375rem] font-bold text-ink">
          {{
            restoreInspection.isFolderBundle
              ? $t('restore.bundleDetected', { format: 'Folder Bundle' })
              : $t('restore.singleFileDetected', { format: '.bbak' })
          }}
        </div>
        <div class="mt-0.5 text-[0.8125rem] text-ink-2 tabular-nums">
          {{ $t('restore.sourceClient', { client: restoreInspection.sourceClient }) }} ·
          {{ $t('restore.createdAt', { date: restoreInspection.createdAt || '—' }) }}
        </div>
        <div class="mt-1 truncate font-mono text-xs text-ink-muted select-text" :title="selectedPath">
          {{ selectedPath }}
        </div>
      </div>

      <UiBadge variant="neutral" size="sm" class="shrink-0">
        {{ restoreInspection.isFolderBundle ? $t('restore.bundleTypeFolder') : $t('restore.bundleTypeFile') }}
      </UiBadge>
    </div>

    <!-- Objects Breakdown Section -->
    <h3 class="mb-2.5 text-sm font-semibold text-ink" :lang="currentLocale">
      {{ $t('restore.objects.title') }}
    </h3>

    <div class="mb-5 divide-y divide-border-subtle border-t border-b border-border-subtle">
      <!-- 1. Beatmaps Row -->
      <div
        :class="[
          'flex items-start gap-3 py-4 transition-opacity',
          restoreInspection.step1.totalSets === 0 && 'opacity-55',
        ]"
      >
        <UiCheckbox
          v-model="includeBeatmaps"
          :disabled="restoreInspection.step1.totalSets === 0"
          class="pt-0.5"
        />
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-2">
            <AppIcon icon="$folder" :size="18" class="shrink-0 text-ink-2" />
            <span class="text-[0.9375rem] font-semibold text-ink">{{ $t('restore.objects.beatmaps') }}</span>
          </div>
          <p class="mt-0.5 text-[0.8125rem] leading-relaxed text-ink-muted tabular-nums">
            {{
              $t('restore.objects.beatmapsDesc', {
                total: restoreInspection.step1.totalSets,
                bundled: restoreInspection.step1.bundledOszCount,
                online: restoreInspection.step1.missingOnlineSetIds.length,
                installed: restoreInspection.step1.alreadyInstalledSets,
              })
            }}
          </p>

          <div v-if="includeBeatmaps" class="mt-3">
            <PathField
              v-model="downloadPath"
              mode="directory"
              :label="$t('download.path')"
              clearable
              @clear="$emit('clearDownloadPath')"
              @browse="$emit('selectDownloadPath')"
            />
          </div>
        </div>
      </div>

      <!-- 2. Skins Row -->
      <div
        :class="[
          'flex items-start gap-3 py-4 transition-opacity',
          restoreInspection.step2.skinsTotal === 0 && 'opacity-55',
        ]"
      >
        <UiCheckbox
          v-model="includeSkins"
          :disabled="restoreInspection.step2.skinsTotal === 0"
          class="pt-0.5"
        />
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-2">
            <AppIcon icon="$fileDocument" :size="18" class="shrink-0 text-ink-2" />
            <span class="text-[0.9375rem] font-semibold text-ink">{{ $t('restore.objects.skins') }}</span>
          </div>
          <p class="mt-0.5 text-[0.8125rem] leading-relaxed text-ink-muted tabular-nums">
            {{
              restoreInspection.step2.skinsTotal > 0
                ? $t('restore.objects.skinsDesc', { count: restoreInspection.step2.skinsTotal })
                : $t('restore.objects.skinsNone')
            }}
          </p>
        </div>
      </div>

      <!-- 3. Scores & Replays Row -->
      <div
        :class="[
          'flex items-start gap-3 py-4 transition-opacity',
          restoreInspection.step2.scoresTotal === 0 && restoreInspection.step2.replaysTotal === 0 && 'opacity-55',
        ]"
      >
        <UiCheckbox
          v-model="includeScores"
          :disabled="restoreInspection.step2.scoresTotal === 0 && restoreInspection.step2.replaysTotal === 0"
          class="pt-0.5"
        />
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-2">
            <AppIcon icon="$play" :size="18" class="shrink-0 text-ink-2" />
            <span class="text-[0.9375rem] font-semibold text-ink">{{ $t('restore.objects.scores') }}</span>
          </div>
          <p class="mt-0.5 text-[0.8125rem] leading-relaxed text-ink-muted tabular-nums">
            {{
              restoreInspection.step2.scoresTotal > 0 || restoreInspection.step2.replaysTotal > 0
                ? $t('restore.objects.scoresDesc', {
                    scores: restoreInspection.step2.scoresTotal,
                    replays: restoreInspection.step2.replaysTotal,
                  })
                : $t('restore.objects.scoresNone')
            }}
          </p>

          <UiAlert
            v-if="restoreInspection.step2.replaysMissingMd5 > 0"
            variant="warning"
            compact
            class="mt-3"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="min-w-0 flex-1">
                {{ $t('restore.guided.orphanedWarning', { count: restoreInspection.step2.replaysMissingMd5 }) }}
              </span>
              <UiButton
                variant="outline"
                size="xs"
                prepend-icon="$fileSearch"
                class="shrink-0"
                @click="$emit('openOrphaned')"
              >
                {{ $t('restore.guided.viewOrphanedReport') }}
              </UiButton>
            </div>
          </UiAlert>
        </div>
      </div>

      <!-- 4. Collections Row -->
      <div
        :class="[
          'flex items-start gap-3 py-4 transition-opacity',
          restoreInspection.step2.collectionsTotal === 0 && 'opacity-55',
        ]"
      >
        <UiCheckbox
          v-model="includeCollections"
          :disabled="restoreInspection.step2.collectionsTotal === 0"
          class="pt-0.5"
        />
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-2">
            <AppIcon icon="$databaseOutline" :size="18" class="shrink-0 text-ink-2" />
            <span class="text-[0.9375rem] font-semibold text-ink">{{ $t('restore.objects.collections') }}</span>
          </div>
          <p class="mt-0.5 text-[0.8125rem] leading-relaxed text-ink-muted tabular-nums">
            {{
              restoreInspection.step2.collectionsTotal > 0
                ? $t('restore.objects.collectionsDesc', { count: restoreInspection.step2.collectionsTotal })
                : $t('restore.objects.collectionsNone')
            }}
          </p>
        </div>
      </div>
    </div>

    <!-- Target Client Selector -->
    <div class="mb-5">
      <div class="mb-2.5 text-sm font-semibold text-ink" :lang="currentLocale">
        {{ $t('restore.targetClientPrompt') }}
      </div>
      <div
        role="radiogroup"
        :aria-label="$t('restore.targetClientPrompt')"
        class="grid grid-cols-2 gap-2.5"
      >
        <UiClientToggle
          mode="radio"
          client="stable"
          :model-value="targetClient === 'stable'"
          :label="$t('settings.database.stable')"
          @update:model-value="targetClient = 'stable'"
        />
        <UiClientToggle
          mode="radio"
          client="lazer"
          :model-value="targetClient === 'lazer'"
          :label="$t('settings.database.lazer')"
          @update:model-value="targetClient = 'lazer'"
        />
      </div>
    </div>

    <UiAlert
      v-if="targetClient === 'stable' && isOsuRunning"
      variant="danger"
      class="mb-4"
    >
      {{ $t('restore.guided.osuRunningAlert', { process: runningProcessName || 'osu!.exe' }) }}
    </UiAlert>

    <UiAlert
      v-if="targetClient === 'stable' && !osuStablePath.trim()"
      variant="warning"
      class="mb-4"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="min-w-0 flex-1">
          {{ $t('restore.guided.missingStablePathAlert') }}
        </span>
        <UiButton
          variant="tonal"
          size="xs"
          prepend-icon="$cog"
          class="shrink-0"
          @click="$emit('goToSettings')"
        >
          {{ $t('notifications.syncError.viewSettings') }}
        </UiButton>
      </div>
    </UiAlert>

    <UiAlert
      v-else-if="targetClient === 'lazer' && !osuLazerPath.trim()"
      variant="info"
      class="mb-4"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="min-w-0 flex-1">
          {{ $t('restore.guided.missingLazerPathAlert') }}
        </span>
        <UiButton
          variant="tonal"
          size="xs"
          prepend-icon="$cog"
          class="shrink-0"
          @click="$emit('goToSettings')"
        >
          {{ $t('notifications.syncError.viewSettings') }}
        </UiButton>
      </div>
    </UiAlert>

    <UiAlert
      v-if="restoreSuccessMessage"
      variant="success"
      :title="$t('restore.guided.restoreSuccess')"
      closable
      class="mb-4"
      @close="$emit('clearSuccess')"
    >
      <div class="space-y-2">
        <p>{{ restoreSuccessMessage }}</p>
        <div
          v-if="lastLazerStagingDir || (targetClient === 'stable' && quarantinedFolderPath && lastRestoreQuarantinedCount > 0)"
          class="flex flex-wrap gap-2"
        >
          <UiButton
            v-if="lastLazerStagingDir"
            variant="tonal"
            size="xs"
            prepend-icon="$folderOpen"
            @click="$emit('openPath', lastLazerStagingDir)"
          >
            {{ $t('restore.guided.openStagingFolder') }}
          </UiButton>
          <UiButton
            v-if="targetClient === 'stable' && quarantinedFolderPath && lastRestoreQuarantinedCount > 0"
            variant="tonal"
            size="xs"
            prepend-icon="$folderOpen"
            @click="$emit('openPath', quarantinedFolderPath)"
          >
            {{ $t('restore.guided.openOrphanedFolder') }}
          </UiButton>
        </div>
      </div>
    </UiAlert>

    <UiAlert
      v-if="restoreErrorMessage"
      variant="danger"
      closable
      class="mb-4"
      @close="$emit('clearError')"
    >
      {{ restoreErrorMessage }}
    </UiAlert>

    <BackupProgressCard
      v-if="isExecutingRestore"
      :active="isExecutingRestore"
      :stage-text="restoreStageText || $t('restore.guided.restoringStable')"
      :percent="restorePercent"
      :indeterminate="restorePercent === undefined || restorePercent <= 0"
      :detail-text="restoreDetailText"
      class="mb-4"
    />

    <UiButton
      variant="primary"
      size="lg"
      block
      prepend-icon="$backupRestore"
      :loading="isExecutingRestore"
      :disabled="
        !hasAnyObjectSelected ||
        (targetClient === 'stable' && isOsuRunning) ||
        (requiresStableTargetPath && targetClient === 'stable' && !osuStablePath.trim()) ||
        isExecutingRestore
      "
      @click="$emit('startRestore')"
    >
      {{ $t('restore.startRestore') }}
    </UiButton>
  </AppIsland>
</template>

<script setup lang="ts">
import AppIsland from '../common/AppIsland.vue'
import PathField from '../common/PathField.vue'
import BackupProgressCard from '../backup/BackupProgressCard.vue'
import {
  AppIcon,
  UiAlert,
  UiBadge,
  UiButton,
  UiCheckbox,
  UiClientToggle
} from '@/components/ui'
import type { RestoreInspectionResult } from '@/preload/electronApiTypes'

defineProps<{
  currentLocale: string
  restoreInspection: RestoreInspectionResult
  selectedPath: string
  isOsuRunning: boolean
  runningProcessName: string
  osuStablePath: string
  osuLazerPath: string
  restoreSuccessMessage: string
  restoreErrorMessage: string
  lastLazerStagingDir: string
  quarantinedFolderPath?: string
  lastRestoreQuarantinedCount: number
  isExecutingRestore: boolean
  restoreStageText: string
  restorePercent?: number
  restoreDetailText: string
  hasAnyObjectSelected: boolean
  requiresStableTargetPath: boolean
}>()

defineEmits<{
  reset: []
  clearDownloadPath: []
  selectDownloadPath: []
  openOrphaned: []
  goToSettings: []
  openPath: [targetPath: string]
  clearSuccess: []
  clearError: []
  startRestore: []
}>()

const includeBeatmaps = defineModel<boolean>('includeBeatmaps', { required: true })
const includeSkins = defineModel<boolean>('includeSkins', { required: true })
const includeScores = defineModel<boolean>('includeScores', { required: true })
const includeCollections = defineModel<boolean>('includeCollections', { required: true })
const downloadPath = defineModel<string>('downloadPath', { required: true })
const targetClient = defineModel<'stable' | 'lazer'>('targetClient', { required: true })
</script>
