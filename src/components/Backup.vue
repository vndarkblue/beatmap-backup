<template>
  <AppViewShell :title="$t('backup.title')" :lang="currentLocale" :wide="hasAnyConfiguredPath">
    <template v-if="hasAnyConfiguredPath" #header-actions>
      <UiSegmentedControl
        :model-value="mainMode"
        :options="mainModeOptions"
        size="md"
        @update:model-value="(val) => (mainMode = val as 'unified' | 'tools')"
      />
    </template>

    <div class="w-full" :lang="currentLocale">
      <!-- Unconfigured Empty State when neither osu!stable nor osu!lazer is configured -->
      <AppIsland v-if="hasCheckedPaths && !hasAnyConfiguredPath" card-class="mb-0">
        <div class="flex flex-col items-center justify-center px-4 py-12 text-center">
          <div
            class="mb-4 flex h-12 w-12 items-center justify-center rounded-xl border border-border bg-panel-muted text-ink-2"
          >
            <AppIcon icon="$folder" :size="24" />
          </div>
          <h2 class="mb-2 text-lg font-semibold text-ink">
            {{ $t('backup.sources.noPathsTitle') }}
          </h2>
          <p class="mb-6 max-w-lg text-sm leading-relaxed text-ink-2">
            {{ $t('backup.sources.noPathsBanner') }}
          </p>
          <UiButton
            variant="primary"
            size="md"
            prepend-icon="$cogOutline"
            @click="$router.push('/settings')"
          >
            {{ $t('settings.database.configurePathsCta') }}
          </UiButton>
        </div>
      </AppIsland>

      <!-- Main Mode 1: Unified Full Backup Hub -->
      <div v-else-if="mainMode === 'unified'" class="unified-backup-layout">
        <BackupScopeCards
          v-model:stable-backup="stableBackup"
          v-model:lazer-backup="lazerBackup"
          v-model:output-format="outputFormat"
          v-model:include-beatmaps="includeBeatmaps"
          v-model:backup-online-ids="backupOnlineIds"
          v-model:backup-local-beatmaps="backupLocalBeatmaps"
          v-model:include-skins="includeSkins"
          v-model:merge-duplicate-skins="mergeDuplicateSkins"
          v-model:include-scores="includeScores"
          v-model:include-orphaned-and-exported-replays="includeOrphanedAndExportedReplays"
          v-model:include-collections="includeCollections"
          v-model:merge-collection-names="mergeCollectionNames"
          :current-locale="currentLocale"
          :is-stable-path-valid="isStablePathValid"
          :is-lazer-path-valid="isLazerPathValid"
          :output-format-options="outputFormatOptions"
          :is-lite-mode="isLiteMode"
          :can-merge-duplicates="canMergeDuplicates"
          :effective-skin-count="effectiveSkinCount"
          :total-skins-count="totalSkinsCount"
          :pinned-custom-count="pinnedCustomCount"
          :total-scores-count="totalScoresCount"
          :effective-collection-count="effectiveCollectionCount"
          :total-collections-count="collections.length"
          @open-skins="showSkinDialog = true"
          @open-collections="showCollectionDialog = true"
        />

        <BackupUnifiedActionBar
          :is-estimating="isEstimating"
          :is-unified-exporting="isUnifiedExporting"
          :unified-stage-text="unifiedStageText"
          :is-lite-mode="isLiteMode"
          :unified-progress-percent="unifiedProgressPercent"
          :unified-progress-item="unifiedProgressItem"
          :unified-success-message="unifiedSuccessMessage"
          :unified-warnings="unifiedWarnings"
          :last-exported-dir="lastExportedDir"
          :unified-error-message="unifiedErrorMessage"
          :include-beatmaps="includeBeatmaps"
          :include-skins="includeSkins"
          :include-scores="includeScores"
          :include-collections="includeCollections"
          :estimate-payload="estimatePayload"
          :is-loading-skins="isLoadingSkins"
          :is-estimating-total="isEstimatingTotal"
          :beatmap-estimate-text="beatmapEstimateText"
          :skin-estimate-text="skinEstimateText"
          :scores-estimate-text="scoresEstimateText"
          :collections-estimate-text="collectionsEstimateText"
          :total-estimated-size-text="totalEstimatedSizeText"
          :can-run-unified-export="canRunUnifiedExport"
          @cancel-export="cancelUnifiedExport"
          @clear-success="unifiedSuccessMessage = ''"
          @clear-warnings="unifiedWarnings = []"
          @clear-error="unifiedErrorMessage = ''"
          @open-folder="openExportedFolder"
          @start-export="handleUnifiedExport"
        />
      </div>

      <!-- Main Mode 2: Standalone Tools (For advanced single-object workflows) -->
      <div v-else class="w-full">
        <div class="mb-4 flex items-center justify-start">
          <UiSegmentedControl
            :model-value="toolsSubTab"
            :options="toolsSubTabOptions"
            size="md"
            @update:model-value="(val) => (toolsSubTab = val as 'beatmaps' | 'skins' | 'collections')"
          />
        </div>

        <div class="w-full">
          <BackupBeatmapsTab
            v-if="toolsSubTab === 'beatmaps'"
            v-model:model-value-stable="stableBackup"
            v-model:model-value-lazer="lazerBackup"
            v-model:model-value-online-ids="backupOnlineIds"
            v-model:model-value-local-beatmaps="backupLocalBeatmaps"
            v-model:model-value-backup-selected-map-replays="includeScores"
            v-model:model-value-include-orphaned-and-exported-replays="includeOrphanedAndExportedReplays"
            :is-stable-path-valid="isStablePathValid"
            :is-lazer-path-valid="isLazerPathValid"
            :pinned-custom-count="pinnedCustomCount"
            :current-locale="currentLocale"
          />

          <BackupSkinsTab
            v-else-if="toolsSubTab === 'skins'"
            v-model:model-value-selected-skin-ids="selectedSkinIds"
            v-model:merge-duplicate-skins="mergeDuplicateSkins"
            :current-locale="currentLocale"
          />

          <BackupCollectionsTab
            v-else
            v-model:model-value-stable="stableBackup"
            v-model:model-value-lazer="lazerBackup"
            v-model:model-value-online-ids="collectionBackupOnlineIds"
            v-model:model-value-local-beatmaps="collectionBackupLocalBeatmaps"
            v-model:model-value-merge-collection-names="mergeCollectionNames"
            v-model:model-value-selected-keys="selectedCollectionKeys"
            :is-stable-path-valid="isStablePathValid"
            :is-lazer-path-valid="isLazerPathValid"
            :collections="collections"
            :sorted-collections="sortedCollections"
            :all-collections-selected="allCollectionsSelected"
            :is-collection-selection-indeterminate="isCollectionSelectionIndeterminate"
            :collection-read-errors="collectionReadErrors"
            :sync-status="syncStatus"
            :is-syncing="isSyncing"
            :is-loading-collections="isLoadingCollections"
            :can-trigger-sync="canTriggerSync"
            :is-sync-cooling-down="isSyncCoolingDown"
            :sync-cooldown-remaining-seconds="syncCooldownRemainingSeconds"
            :sort-key="sortKey"
            :get-sort-indicator="getSortIndicator"
            :get-source-label="getSourceLabel"
            :estimate-message="collectionEstimateMessage"
            :estimate-error="collectionEstimateError"
            :is-estimating="isEstimatingCollections"
            :can-export="canExportCollections"
            :is-exporting="isExportingCollections"
            :local-export-progress="localExportProgress"
            :status-message="collectionStatusMessage"
            :is-success="isCollectionSuccess"
            :current-locale="currentLocale"
            @toggle-select-all="toggleSelectAllCollections"
            @set-sort="setSort"
            @sync-missing="syncMissingNow"
            @retry-not-found="retryNotFoundNow"
            @export="handleCollectionExport"
          />
        </div>
      </div>

      <!-- Customization Dialog 1: Skins Selector Dialog -->
      <UiDialog
        v-model:open="showSkinDialog"
        :title="$t('backup.unified.manageSkins')"
        size="xl"
        persistent
      >
        <div :lang="currentLocale">
          <BackupSkinsTab
            v-model:model-value-selected-skin-ids="selectedSkinIds"
            v-model:merge-duplicate-skins="mergeDuplicateSkins"
            :sources="activeSources"
            :dialog-mode="true"
            :current-locale="currentLocale"
          />
        </div>
        <template #footer>
          <div class="flex w-full items-center justify-between">
            <span class="text-xs text-ink-2">
              {{ $t('backup.unified.selectedSkinsSummary', { selected: effectiveSkinCount, total: totalSkinsCount }) }}
            </span>
            <UiButton variant="primary" @click="showSkinDialog = false">
              {{ $t('restore.close') }}
            </UiButton>
          </div>
        </template>
      </UiDialog>

      <!-- Customization Dialog 2: Collections Selector Dialog -->
      <UiDialog
        v-model:open="showCollectionDialog"
        :title="$t('backup.unified.manageCollections')"
        size="xl"
        persistent
      >
        <div :lang="currentLocale">
          <BackupCollectionsTab
            v-model:model-value-stable="stableBackup"
            v-model:model-value-lazer="lazerBackup"
            v-model:model-value-online-ids="collectionBackupOnlineIds"
            v-model:model-value-local-beatmaps="collectionBackupLocalBeatmaps"
            v-model:model-value-merge-collection-names="mergeCollectionNames"
            v-model:model-value-selected-keys="selectedCollectionKeys"
            :is-stable-path-valid="isStablePathValid"
            :is-lazer-path-valid="isLazerPathValid"
            :hide-source-toggles="true"
            :dialog-mode="true"
            :collections="collections"
            :sorted-collections="sortedCollections"
            :all-collections-selected="allCollectionsSelected"
            :is-collection-selection-indeterminate="isCollectionSelectionIndeterminate"
            :collection-read-errors="collectionReadErrors"
            :sync-status="syncStatus"
            :is-syncing="isSyncing"
            :is-loading-collections="isLoadingCollections"
            :can-trigger-sync="canTriggerSync"
            :is-sync-cooling-down="isSyncCoolingDown"
            :sync-cooldown-remaining-seconds="syncCooldownRemainingSeconds"
            :sort-key="sortKey"
            :get-sort-indicator="getSortIndicator"
            :get-source-label="getSourceLabel"
            :estimate-message="collectionEstimateMessage"
            :estimate-error="collectionEstimateError"
            :is-estimating="isEstimatingCollections"
            :can-export="canExportCollections"
            :is-exporting="isExportingCollections"
            :local-export-progress="localExportProgress"
            :status-message="collectionStatusMessage"
            :is-success="isCollectionSuccess"
            :current-locale="currentLocale"
            @toggle-select-all="toggleSelectAllCollections"
            @set-sort="setSort"
            @sync-missing="syncMissingNow"
            @retry-not-found="retryNotFoundNow"
            @export="handleCollectionExport"
          />
        </div>
        <template #footer>
          <div class="flex w-full items-center justify-between">
            <span class="text-xs text-ink-2">
              {{ $t('backup.unified.selectedCollectionsSummary', { selected: effectiveCollectionCount, total: collections.length }) }}
            </span>
            <UiButton variant="primary" @click="showCollectionDialog = false">
              {{ $t('restore.close') }}
            </UiButton>
          </div>
        </template>
      </UiDialog>
    </div>
  </AppViewShell>
</template>

<script setup lang="ts">
import { ref, computed, watch, onBeforeUnmount, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute } from 'vue-router'
import AppIsland from './common/AppIsland.vue'
import AppViewShell from './common/AppViewShell.vue'
import BackupBeatmapsTab from './backup/BackupBeatmapsTab.vue'
import BackupSkinsTab from './backup/BackupSkinsTab.vue'
import BackupCollectionsTab from './backup/BackupCollectionsTab.vue'
import BackupScopeCards from './backup/BackupScopeCards.vue'
import BackupUnifiedActionBar from './backup/BackupUnifiedActionBar.vue'
import { useBackupWorkflow } from '../composables/useBackupWorkflow'
import { useUnifiedBackup } from '../composables/useUnifiedBackup'
import {
  AppIcon,
  UiButton,
  UiDialog,
  UiSegmentedControl,
  type UiRadioOption,
  type UiSegmentOption
} from '@/components/ui'

const { locale, t } = useI18n()
const route = useRoute()
const currentLocale = computed(() => locale.value)

const mainMode = ref<'unified' | 'tools'>('unified')
const toolsSubTab = ref<'beatmaps' | 'skins' | 'collections'>('beatmaps')
const showSkinDialog = ref(false)
const showCollectionDialog = ref(false)

const mainModeOptions = computed<UiSegmentOption[]>(() => [
  { value: 'unified', label: t('backup.tabs.unified'), icon: '$backupRestore' },
  { value: 'tools', label: t('backup.tabs.tools'), icon: '$wrench' }
])

const toolsSubTabOptions = computed<UiSegmentOption[]>(() => [
  { value: 'beatmaps', label: t('backup.tabs.beatmaps'), icon: '$folder' },
  { value: 'skins', label: t('backup.tabs.skins'), icon: '$fileDocument' },
  { value: 'collections', label: t('backup.tabs.collections'), icon: '$databaseOutline' }
])

const outputFormatOptions = computed<UiRadioOption[]>(() => [
  {
    value: 'bundle',
    label: t('backup.unified.modeBundle'),
    description: t('backup.unified.modeBundleDesc')
  },
  {
    value: 'manifest',
    label: t('backup.unified.modeManifest'),
    description: t('backup.unified.modeManifestDesc')
  }
])

const {
  stableBackup,
  lazerBackup,
  backupOnlineIds,
  backupLocalBeatmaps,
  mergeCollectionNames,
  collectionBackupOnlineIds,
  collectionBackupLocalBeatmaps,
  isExportingCollections,
  localExportProgress,
  isSyncing,
  isLoadingCollections,
  collectionStatusMessage,
  isCollectionSuccess,
  collections,
  selectedCollectionKeys,
  collectionReadErrors,
  sortKey,
  syncStatus,
  isEstimating,
  estimatePayload,
  isEstimatingCollections,
  collectionEstimateMessage,
  collectionEstimateError,
  canExportCollections,
  allCollectionsSelected,
  isCollectionSelectionIndeterminate,
  sortedCollections,
  syncCooldownRemainingSeconds,
  isSyncCoolingDown,
  canTriggerSync,
  setSort,
  getSortIndicator,
  getSourceLabel,
  toggleSelectAllCollections,
  syncMissingNow,
  retryNotFoundNow,
  handleCollectionExport,
  initialize,
  teardown
} = useBackupWorkflow()

const {
  includeBeatmaps,
  includeSkins,
  includeScores,
  includeCollections,
  outputFormat,
  isLiteMode,
  includeOrphanedAndExportedReplays,
  pinnedCustomCount,
  totalScoresCount,
  selectedSkinIds,
  mergeDuplicateSkins,
  isLoadingSkins,
  canMergeDuplicates,
  activeSources,
  totalSkinsCount,
  effectiveSkinCount,
  isUnifiedExporting,
  unifiedProgressPercent,
  unifiedStageText,
  unifiedProgressItem,
  unifiedSuccessMessage,
  unifiedWarnings,
  unifiedErrorMessage,
  lastExportedDir,
  effectiveCollectionCount,
  canRunUnifiedExport,
  beatmapEstimateText,
  skinEstimateText,
  scoresEstimateText,
  collectionsEstimateText,
  isEstimatingTotal,
  totalEstimatedSizeText,
  isStablePathValid,
  isLazerPathValid,
  loadSkinsMetadata,
  updateScoresAndReplays,
  handleUnifiedExport,
  cancelUnifiedExport,
  openExportedFolder,
  refreshPathValidity,
  connectMultiProgress
} = useUnifiedBackup({
  stableBackup,
  lazerBackup,
  backupOnlineIds,
  backupLocalBeatmaps,
  mergeCollectionNames,
  collections,
  selectedCollectionKeys,
  isEstimating,
  estimatePayload
})

function syncFromRouteQuery(): void {
  if (route.query.mode === 'tools' || route.query.mode === 'custom') {
    mainMode.value = 'tools'
  }
  if (
    route.query.tab === 'beatmaps' ||
    route.query.tab === 'skins' ||
    route.query.tab === 'collections'
  ) {
    mainMode.value = 'tools'
    toolsSubTab.value = route.query.tab
  }
}

watch(
  () => route.query,
  () => {
    syncFromRouteQuery()
  }
)

const hasCheckedPaths = ref(false)
const hasAnyConfiguredPath = computed(() => isStablePathValid.value || isLazerPathValid.value)

let unlistenMultiProgress: (() => void) | null = null

onMounted(() => {
  void refreshPathValidity().finally(() => {
    hasCheckedPaths.value = true
  })
  syncFromRouteQuery()
  initialize()
  void loadSkinsMetadata()
  void updateScoresAndReplays()
  unlistenMultiProgress = connectMultiProgress()
})

onBeforeUnmount(() => {
  teardown()
  unlistenMultiProgress?.()
})
</script>

<style scoped>
.unified-backup-layout {
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: 16px;
}

@media (min-width: 1180px) {
  .unified-backup-layout {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 26rem;
    gap: 1.25rem;
    align-items: start;
  }
}

@media (min-width: 1600px) {
  .unified-backup-layout {
    grid-template-columns: minmax(0, 1fr) 28rem;
  }
}
</style>
