<template>
  <AppViewShell :title="$t('restore.title')" :lang="currentLocale">
    <div :class="['w-full space-y-4', showRecoveryDialog && 'pointer-events-none blur-[2px] select-none']">
      <!-- State 1: Active Download Manager (when mirror queue is active) -->
      <AppIsland v-if="showDownloadManager" card-class="mb-0" icon="$download">
        <template #title>
          {{ $t('restore.activeProgressTitle') }}
        </template>
        <template #header-extra>
          <UiBadge variant="pink" size="sm">
            <UiSpinner :size="12" class="text-accent-pink" />
            <span>{{ $t('restore.downloadingBadge') }}</span>
          </UiBadge>
        </template>

        <p class="mb-4 text-[12.5px] leading-relaxed text-ink-muted" :lang="currentLocale">
          {{ $t('restore.activeProgressSubtitle') }}
        </p>

        <!-- Two-Phase Restore Status Banner -->
        <UiAlert
          v-if="pendingPhase2Restore && isQueueInactive && failedDownloadFiles.length > 0"
          variant="warning"
          :title="$t('restore.twoPhase.phase1PartialTitle', { count: failedDownloadFiles.length })"
          class="mb-4"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="min-w-0 flex-1">
              {{ $t('restore.twoPhase.phase1PartialDesc') }}
            </span>
            <UiButton
              variant="primary"
              size="xs"
              prepend-icon="$backupRestore"
              class="shrink-0"
              @click="handleProceedPhase2Now"
            >
              {{ $t('restore.twoPhase.proceedPhase2Now') }}
            </UiButton>
          </div>
        </UiAlert>

        <UiAlert
          v-else-if="pendingPhase2Restore"
          variant="info"
          :title="$t('restore.twoPhase.phase1ActiveTitle')"
          class="mb-4"
        >
          {{ $t('restore.twoPhase.phase1ActiveDesc') }}
        </UiAlert>

        <DownloadQueueOverview
          :is-paused="isPaused"
          :confirming-stop="confirmingStop"
          :completed-files="completedFiles"
          :total-files="totalFiles"
          :queue-progress="queueProgress"
          :current-locale="currentLocale"
          :can-dismiss="
            isQueueInactive && (failedDownloadFiles.length > 0 || completedDownloadFiles.length > 0)
          "
          @toggle-pause="togglePause"
          @request-stop="requestStopDownload"
          @confirm-stop="handleStopDownload"
          @cancel-stop="cancelStopDownload"
          @dismiss-queue="handleDismissDownloadQueue"
        />

        <DownloadActiveTable
          v-model:model-value-show-completed="showCompletedDownloads"
          v-model:model-value-show-failed="showFailedDownloads"
          :visible-downloading-files="visibleDownloadingFiles"
          :completed-download-files="completedDownloadFiles"
          :failed-download-files="failedDownloadFiles"
          :is-paused="isPaused"
          :is-retrying="isRetryingFailed"
          :is-exporting-failed="isExportingFailed"
          :get-status-text="getStatusText"
          :get-status-color="getStatusColor"
          :get-status-icon="getStatusIcon"
          :get-download-file-name="getDownloadFileName"
          :format-speed="formatSpeed"
          :format-time="formatTime"
          @retry-failed="() => handleRetryFailed(onFeedback)"
          @export-failed-backup="() => handleExportFailedBackup(onFeedback)"
        />
      </AppIsland>

      <!-- State 2: Backup Inspected & Object Breakdown Dashboard -->
      <RestoreInspectionCard
        v-else-if="restoreInspection"
        v-model:include-beatmaps="includeBeatmaps"
        v-model:include-skins="includeSkins"
        v-model:include-scores="includeScores"
        v-model:include-collections="includeCollections"
        v-model:download-path="downloadPath"
        v-model:target-client="targetClient"
        :current-locale="currentLocale"
        :restore-inspection="restoreInspection"
        :selected-path="selectedPath"
        :is-osu-running="isOsuRunning"
        :running-process-name="runningProcessName"
        :osu-stable-path="osuStablePath"
        :osu-lazer-path="osuLazerPath"
        :restore-success-message="restoreSuccessMessage"
        :restore-error-message="restoreErrorMessage"
        :last-lazer-staging-dir="lastLazerStagingDir"
        :quarantined-folder-path="quarantinedFolderPath"
        :last-restore-quarantined-count="lastRestoreQuarantinedCount"
        :is-executing-restore="isExecutingRestore"
        :restore-stage-text="restoreStageText"
        :restore-percent="restorePercent"
        :restore-detail-text="restoreDetailText"
        :has-any-object-selected="hasAnyObjectSelected"
        :requires-stable-target-path="requiresStableTargetPath"
        @reset="resetSelection"
        @clear-download-path="clearDownloadPath"
        @select-download-path="selectDownloadPath"
        @open-orphaned="showOrphanedDialog = true"
        @go-to-settings="goToSettings"
        @open-path="openPathInShell"
        @clear-success="restoreSuccessMessage = ''"
        @clear-error="restoreErrorMessage = ''"
        @start-restore="handleStartRestore"
      />

      <!-- State 3: Ingestion Zone (Initial State - select file or folder) -->
      <RestoreBundlePanel
        v-else
        :current-locale="currentLocale"
        :is-inspecting="isInspecting"
        :inspect-stage-text="inspectStageText"
        :inspect-percent="inspectPercent"
        :inspect-detail-text="inspectDetailText"
        :inspection-error="inspectionError"
        @select-file="handleFileSelect"
        @select-folder="handleFolderSelect"
        @clear-error="inspectionError = ''"
      />
    </div>

    <!-- Recovery Download Queue Dialog -->
    <DownloadRecoveryDialog
      v-model="showRecoveryDialog"
      :recovery-state="recoveryState"
      :show-discard-confirm="showDiscardConfirm"
      :recovery-action-loading="recoveryActionLoading"
      :current-locale="currentLocale"
      @discard="() => handleDiscardRecovery(undefined, onRecoveryError)"
      @resume="() => handleResumeRecovery(undefined, onRecoveryError)"
    />

    <!-- Orphaned Replays Diagnostic Report Dialog -->
    <OrphanedReplaysDialog
      v-if="restoreInspection"
      v-model="showOrphanedDialog"
      :orphaned-replays="restoreInspection.step2.orphanedReplays"
      :quarantined-path="quarantinedFolderPath"
      :backup-path="selectedPath"
    />

    <!-- Completion Toast -->
    <UiToast
      v-model:open="showCompletedToast"
      variant="success"
      :timeout="FRONTEND_TIMINGS_MS.DOWNLOAD_COMPLETED_TOAST"
      :message="completedToastMessage"
      :action-label="$t('notifications.actions.openFolder')"
      @action="openFolder"
    />
  </AppViewShell>
</template>

<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { FRONTEND_TIMINGS_MS } from '@/config/frontendConstants'
import { useDownloadSettings } from '../composables/useDownloadSettings'
import { useDownloadQueue, type QueueSummary } from '../composables/useDownloadQueue'
import { useRestoreSettings } from '../composables/useRestoreSettings'
import { useRestoreWizard } from '../composables/useRestoreWizard'
import AppViewShell from './common/AppViewShell.vue'
import AppIsland from './common/AppIsland.vue'
import DownloadQueueOverview from './download/DownloadQueueOverview.vue'
import DownloadActiveTable from './download/DownloadActiveTable.vue'
import DownloadRecoveryDialog from './download/DownloadRecoveryDialog.vue'
import OrphanedReplaysDialog from './download/OrphanedReplaysDialog.vue'
import RestoreBundlePanel from './restore/RestoreBundlePanel.vue'
import RestoreInspectionCard from './restore/RestoreInspectionCard.vue'
import { UiAlert, UiBadge, UiButton, UiSpinner, UiToast } from '@/components/ui'

const { locale, t } = useI18n()
const currentLocale = computed(() => locale.value)

const statusMessage = ref('')
const isSuccess = ref(false)

const {
  skinConflictPolicy,
  smartScoreMerge,
  collectionMergeMode,
  syncFromBackend: syncRestoreFromBackend
} = useRestoreSettings()

const {
  threadCount,
  selectedSources,
  removeFromStable,
  removeFromLazer,
  noVideo,
  load: loadDownloadSettings
} = useDownloadSettings()

const {
  showDownloadManager,
  isPaused,
  confirmingStop,
  completedFiles,
  totalFiles,
  queueProgress,
  showCompletedToast,
  completedSummary,
  completedDownloadPath,
  showCompletedDownloads,
  showFailedDownloads,
  isRetryingFailed,
  isExportingFailed,
  showRecoveryDialog,
  showDiscardConfirm,
  recoveryActionLoading,
  recoveryState,
  completedDownloadFiles,
  failedDownloadFiles,
  isQueueInactive,
  visibleDownloadingFiles,
  checkRecoveryQueue,
  syncQueueRuntimeState,
  handleResumeRecovery,
  handleDiscardRecovery,
  getStatusIcon,
  getStatusColor,
  getStatusText,
  formatSpeed,
  formatTime,
  getDownloadFileName,
  togglePause,
  requestStopDownload,
  confirmStopDownload,
  cancelStopDownload,
  openFolder,
  handleRetryFailed,
  handleExportFailedBackup,
  handleDismissQueue,
  connectDownloadEvents,
  disconnectDownloadEvents
} = useDownloadQueue()

const {
  selectedPath,
  isInspecting,
  inspectPercent,
  inspectStageText,
  inspectDetailText,
  inspectionError,
  restoreInspection,
  showOrphanedDialog,
  quarantinedFolderPath,
  targetClient,
  includeBeatmaps,
  includeSkins,
  includeScores,
  includeCollections,
  downloadPath,
  osuStablePath,
  osuLazerPath,
  isOsuRunning,
  runningProcessName,
  isExecutingRestore,
  restorePercent,
  restoreStageText,
  restoreDetailText,
  restoreSuccessMessage,
  restoreErrorMessage,
  lastLazerStagingDir,
  lastRestoreQuarantinedCount,
  pendingPhase2Restore,
  phase2Plan,
  hasAnyObjectSelected,
  requiresStableTargetPath,
  goToSettings,
  openPathInShell,
  checkOsuLock,
  executePhase2Restore,
  handleProceedPhase2Now,
  handleFileSelect,
  handleFolderSelect,
  resetSelection,
  selectDownloadPath,
  clearDownloadPath,
  handleStartRestore
} = useRestoreWizard({
  skinConflictPolicy,
  smartScoreMerge,
  collectionMergeMode,
  threadCount,
  selectedSources,
  removeFromStable,
  removeFromLazer,
  noVideo,
  showDownloadManager,
  totalFiles,
  completedDownloadPath
})

const completedToastMessage = computed(() => {
  const title = t('notifications.download.completed.title')
  const summary = completedSummary.value
  if (!summary) return title
  const failedPart = summary.failed && summary.failed > 0 ? ` · ${summary.failed} failed` : ''
  return `${title}: ${summary.success}/${summary.total} · ${summary.downloadPath || ''}${failedPart}`
})

const onFeedback = (msg: string, success: boolean): void => {
  statusMessage.value = msg
  isSuccess.value = success
}

const onRecoveryError = (msg: string): void => {
  isSuccess.value = false
  statusMessage.value = msg
}

const loadSettings = async (): Promise<void> => {
  try {
    const data = await window.electronAPI.settings.get()
    osuStablePath.value = data.osuStablePath || ''
    osuLazerPath.value = data.osuLazerPath || ''
    if (data.downloadPath) {
      downloadPath.value = data.downloadPath
    }
    loadDownloadSettings(data)
    syncRestoreFromBackend(data)
  } catch (error) {
    console.error('Failed to load settings:', error)
    loadDownloadSettings()
  }
}

const handleStopDownload = async (): Promise<void> => {
  pendingPhase2Restore.value = false
  phase2Plan.value = null
  await confirmStopDownload()
}

const handleDismissDownloadQueue = async (): Promise<void> => {
  pendingPhase2Restore.value = false
  phase2Plan.value = null
  await handleDismissQueue()
}

onMounted(async () => {
  await loadSettings()
  void syncQueueRuntimeState()
  void checkRecoveryQueue()
  void checkOsuLock()
  await connectDownloadEvents(
    (summary: QueueSummary | null) => {
      if (summary) {
        isSuccess.value = summary.failed === 0
        statusMessage.value =
          summary.failed > 0
            ? t('download.finishedWithErrors', {
                success: summary.success,
                total: summary.total,
                failed: summary.failed
              })
            : t('download.finished', { success: summary.success })
      } else {
        isSuccess.value = false
        statusMessage.value = t('download.cancelled')
      }
    },
    (summary: QueueSummary) => {
      if (!pendingPhase2Restore.value || !phase2Plan.value) return
      const resolvedDir = summary.downloadPath || phase2Plan.value.downloadPath
      phase2Plan.value = {
        ...phase2Plan.value,
        downloadPath: resolvedDir
      }

      if (summary.failed === 0) {
        const plan = phase2Plan.value
        pendingPhase2Restore.value = false
        phase2Plan.value = null
        void (async () => {
          try {
            await window.electronAPI.download.clearQueue()
          } catch {
            showDownloadManager.value = false
          }
          await executePhase2Restore(plan)
        })()
      }
    }
  )
})

onUnmounted(() => {
  disconnectDownloadEvents()
})
</script>
