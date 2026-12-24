<template>
  <AppViewShell :title="$t('settings.title')" :lang="currentLocale">
    <template #header-actions>
      <UiSegmentedControl
        :model-value="activeTab"
        :options="settingsTabs"
        :aria-label="$t('settings.title')"
        size="md"
        @update:model-value="(val) => (activeTab = String(val))"
      />
    </template>

    <div class="w-full space-y-4">
      <!-- Tab Panels -->
      <div class="w-full">
        <div v-show="activeTab === 'paths'">
          <SettingsPathsCard
            v-model:model-value-stable="osuStablePath"
            v-model:model-value-lazer="osuLazerPath"
            v-model:current-locale="currentLocale"
            :osu-stable-placeholder="osuStablePlaceholder"
            :osu-lazer-placeholder="osuLazerPlaceholder"
            :stable-error="stablePathError"
            :lazer-error="lazerPathError"
            :show-auto-detect-warning-inline="showAutoDetectWarningInline"
            :is-general-default="isGeneralDefault"
            :is-resetting="isResetting"
            :available-locales="availableLocales"
            @select-stable-path="selectOsuStablePath"
            @select-lazer-path="selectOsuLazerPath"
            @reset-general="resetGeneralSettings"
          />
        </div>

        <div v-show="activeTab === 'download'">
          <SettingsDownloadCard
            v-model:model-value-thread-count="threadCount"
            v-model:model-value-remove-from-stable="removeFromStable"
            v-model:model-value-remove-from-lazer="removeFromLazer"
            v-model:model-value-no-video="noVideo"
            v-model:model-value-wait-for-downloads-on-pause="waitForDownloadsOnPause"
            :thread-count-label="threadCountLabel"
            :is-download-default="isDownloadDefault"
            :is-resetting="isResetting"
            :is-stable-path-valid="isStablePathValid"
            :is-lazer-path-valid="isLazerPathValid"
            :wait-for-downloads-help-text="waitForDownloadsHelpText"
            :current-locale="currentLocale"
            :has-beatconnect-token="hasBeatconnectToken"
            :mirror-statuses="mirrorStatuses"
            :is-loading-mirrors="isLoadingMirrors"
            @reset-download="resetDownloadSettings"
            @save-beatconnect-token="saveBeatconnectToken"
            @clear-beatconnect-token="clearBeatconnectToken"
            @refresh-mirrors="loadMirrorsStatus"
            @go-to-paths="activeTab = 'paths'"
          />
        </div>

        <div v-show="activeTab === 'database'">
          <SettingsDatabaseCard
            :database-status="databaseStatus"
            :stable-status="stableStatus"
            :lazer-status="lazerStatus"
            :is-stable-configured="isStablePathValid"
            :is-lazer-configured="isLazerPathValid"
            :format-sync-time="formatSyncTime"
            :is-syncing="isSyncing"
            :is-scanning-songs="isScanningSongs"
            :sync-message="syncMessage"
            :sync-message-is-error="syncMessageIsError"
            :can-sync-database="canSyncDatabase"
            :current-locale="currentLocale"
            @trigger-sync="triggerDatabaseSync"
            @scan-songs="handleScanSongs"
            @clear-cache="handleClearCache"
            @go-to-paths="activeTab = 'paths'"
          />
        </div>

        <div v-show="activeTab === 'restore'">
          <SettingsRestoreCard :current-locale="currentLocale" />
        </div>

        <div v-show="activeTab === 'about'" class="flex flex-col gap-4">
          <SettingsAboutCard :current-locale="currentLocale" />
          <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <SettingsDiagnosticCard :current-locale="currentLocale" />
            <SettingsResetCard
              :current-locale="currentLocale"
              :reset-feedback-message="resetFeedbackMessage"
              :reset-feedback-class="resetFeedbackClass"
              :show-reset-all-confirm="showResetAllConfirm"
              :is-resetting="isResetting"
              :confirm-hold-style="confirmHoldStyle"
              @cancel-reset-all="cancelResetAllConfirm"
              @request-reset-all="requestResetAllConfirm"
              @start-reset-all-hold="startResetAllHold"
              @cancel-reset-all-hold="cancelResetAllHold"
            />
          </div>
        </div>
      </div>
    </div>
  </AppViewShell>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import {
  FRONTEND_DEFAULTS,
  FRONTEND_TIMINGS_MS,
  STORAGE_KEYS,
} from '@/config/frontendConstants';
import { UiSegmentedControl } from '@/components/ui';
import type { DatabaseStatus, MirrorStatus } from '@/preload/electronApiTypes';
import { useDownloadSettings } from '../composables/useDownloadSettings';
import { useRestoreSettings } from '../composables/useRestoreSettings';
import { languageFlags, languageNames } from '../i18n';
import { canSyncDatabaseSource, getDatabaseSourceStatus } from '../utils/databaseStatus';
import AppViewShell from './common/AppViewShell.vue';
import SettingsAboutCard from './settings/SettingsAboutCard.vue';
import SettingsDatabaseCard from './settings/SettingsDatabaseCard.vue';
import SettingsDiagnosticCard from './settings/SettingsDiagnosticCard.vue';
import SettingsDownloadCard from './settings/SettingsDownloadCard.vue';
import SettingsPathsCard from './settings/SettingsPathsCard.vue';
import SettingsResetCard from './settings/SettingsResetCard.vue';
import SettingsRestoreCard from './settings/SettingsRestoreCard.vue';

const { t, locale } = useI18n();
const activeTab = ref('paths');

const settingsTabs = computed(() => [
  { value: 'paths', label: t('settings.general'), icon: '$cogOutline' },
  { value: 'download', label: t('settings.downloadTab'), icon: '$downloadOutline' },
  { value: 'database', label: t('settings.database.title'), icon: '$databaseOutline' },
  { value: 'restore', label: t('settings.restore.title'), icon: '$backupRestore' },
  { value: 'about', label: t('settings.about.title'), icon: '$informationOutline' },
]);

// General Settings
const osuStablePath = ref('');
const osuLazerPath = ref('');
const stablePathError = ref('');
const lazerPathError = ref('');

// Download settings from composable
const {
  threadCount,
  removeFromStable,
  removeFromLazer,
  noVideo,
  waitForDownloadsOnPause,
  load: loadDownloadSettings,
} = useDownloadSettings();
const { syncFromBackend: syncRestoreFromBackend } = useRestoreSettings();

// Computed properties
const availableLocales = computed(() =>
  Object.entries(languageNames).map(([value, text]) => ({
    value,
    text,
    flagCode: languageFlags[value as keyof typeof languageFlags],
  })),
);

const currentLocale = computed({
  get: () => locale.value,
  set: (value: string) => {
    locale.value = value;
    localStorage.setItem(STORAGE_KEYS.LOCALE, value);
    document.documentElement.lang = value;
    if (value === 'en' || value === 'vi' || value === 'ja') {
      void window.electronAPI?.settings?.update({ locale: value }).catch(() => {});
    }
  },
});

const threadCountLabel = computed(() => {
  return `${t('settings.downloadOptions.threadCount')}: ${threadCount.value}`;
});
const waitForDownloadsHelpText = computed(() =>
  waitForDownloadsOnPause.value
    ? t('settings.downloadOptions.waitForDownloadsHelpOn')
    : t('settings.downloadOptions.waitForDownloadsHelpOff'),
);

const isStablePathValid = computed(() => !!osuStablePath.value);
const isLazerPathValid = computed(() => !!osuLazerPath.value);
const isWindows = computed(() => navigator.userAgent.toLowerCase().includes('windows'));
const osuStablePlaceholder = computed(() =>
  isWindows.value ? 'C:\\Users\\<you>\\AppData\\Local\\osu!' : '',
);
const osuLazerPlaceholder = computed(() =>
  isWindows.value ? 'C:\\Users\\<you>\\AppData\\Local\\osu' : '',
);
const showAutoDetectWarningInline = ref(false);
let autoDetectWarningTimer: number | null = null;

const databaseStatus = ref<DatabaseStatus | null>(null);
const stableStatus = computed(() =>
  getDatabaseSourceStatus(databaseStatus.value?.stable, osuStablePath.value),
);
const lazerStatus = computed(() =>
  getDatabaseSourceStatus(databaseStatus.value?.lazer, osuLazerPath.value),
);
const canSyncDatabase = computed(
  () =>
    canSyncDatabaseSource(databaseStatus.value?.stable, osuStablePath.value) ||
    canSyncDatabaseSource(databaseStatus.value?.lazer, osuLazerPath.value),
);
const isSyncing = ref(false);
const syncMessage = ref('');
const syncMessageIsError = ref(false);
const isResetting = ref(false);
const showResetAllConfirm = ref(false);
const resetHoldProgress = ref(0);
const resetFeedbackMessage = ref('');
const resetFeedbackClass = ref('');
let resetHoldRaf: number | null = null;
let resetHoldStartedAt = 0;
let isResetHoldActive = false;
let unsubscribeDatabaseSync: (() => void) | null = null;
const RESET_HOLD_MS = 727;

const loadSettings = async (): Promise<void> => {
  try {
    const data = await window.electronAPI.settings.get();
    osuStablePath.value = data.osuStablePath || '';
    osuLazerPath.value = data.osuLazerPath || '';
    hasBeatconnectToken.value = Boolean(data.hasBeatconnectToken);
    loadDownloadSettings(data);
    syncRestoreFromBackend(data);
  } catch (error) {
    console.error('Failed to load settings:', error);
    loadDownloadSettings();
  }
};

const loadDatabaseStatus = async (): Promise<void> => {
  try {
    databaseStatus.value = await window.electronAPI.database.getStatus();
  } catch (error) {
    console.error('Failed to load database status:', error);
  }
};

const loadAutoDetectWarning = async (): Promise<void> => {
  try {
    const data = await window.electronAPI.settings.getAutoDetectStatus();
    if (!data.showWarning) return;
    showAutoDetectWarningInline.value = true;
    if (autoDetectWarningTimer) {
      window.clearTimeout(autoDetectWarningTimer);
    }
    autoDetectWarningTimer = window.setTimeout(() => {
      showAutoDetectWarningInline.value = false;
      autoDetectWarningTimer = null;
    }, FRONTEND_TIMINGS_MS.AUTO_DETECT_WARNING_HIDE);
  } catch (error) {
    console.error('Failed to load auto-detect warning state:', error);
  }
};

const hasBeatconnectToken = ref(false);
const mirrorStatuses = ref<MirrorStatus[]>([]);
const isLoadingMirrors = ref(false);

let hasLoadedMirrors = false;

const loadMirrorsIfNeeded = (): void => {
  if (activeTab.value === 'download' && !hasLoadedMirrors) {
    hasLoadedMirrors = true;
    void loadMirrorsStatus();
  }
};

const saveBeatconnectToken = async (token: string): Promise<void> => {
  try {
    await window.electronAPI.settings.setBeatconnectToken(token);
    hasBeatconnectToken.value = !!token;
    hasLoadedMirrors = true;
    await loadMirrorsStatus();
  } catch (error) {
    console.error('Failed to save BeatConnect token:', error);
  }
};

const clearBeatconnectToken = async (): Promise<void> => {
  try {
    await window.electronAPI.settings.setBeatconnectToken('');
    hasBeatconnectToken.value = false;
    hasLoadedMirrors = true;
    await loadMirrorsStatus();
  } catch (error) {
    console.error('Failed to clear BeatConnect token:', error);
  }
};

const loadMirrorsStatus = async (): Promise<void> => {
  isLoadingMirrors.value = true;
  try {
    mirrorStatuses.value = await window.electronAPI.system.getMirrorsStatus();
  } catch (error) {
    console.error('Failed to load mirrors status:', error);
  } finally {
    isLoadingMirrors.value = false;
  }
};

const saveOsuStablePath = async (path: string): Promise<void> => {
  await window.electronAPI.settings.update({ osuStablePath: path });
};

const saveOsuLazerPath = async (path: string): Promise<void> => {
  await window.electronAPI.settings.update({ osuLazerPath: path });
};

const selectOsuStablePath = async (): Promise<void> => {
  stablePathError.value = '';
  const dir = await window.electronAPI.system.selectDirectory();
  if (!dir) return;
  const validation = await window.electronAPI.settings.validatePath('stable', dir);
  if (validation.valid) {
    osuStablePath.value = dir;
    await saveOsuStablePath(dir);
    await loadSettings();
    await loadDatabaseStatus();
  } else {
    stablePathError.value = t('settings.errors.invalidStablePath');
  }
};

const selectOsuLazerPath = async (): Promise<void> => {
  lazerPathError.value = '';
  const dir = await window.electronAPI.system.selectDirectory();
  if (!dir) return;
  const validation = await window.electronAPI.settings.validatePath('lazer', dir);
  if (validation.valid) {
    osuLazerPath.value = dir;
    await saveOsuLazerPath(dir);
    await loadSettings();
    await loadDatabaseStatus();
  } else {
    lazerPathError.value = t('settings.errors.realmNotFound');
  }
};

const formatSyncTime = (timestamp: number | null): string => {
  if (!timestamp) return t('settings.database.never');
  return new Date(timestamp).toLocaleString();
};

const ensureDatabaseEvents = (): void => {
  if (unsubscribeDatabaseSync) return;
  unsubscribeDatabaseSync = window.electronAPI.database.onSyncProgress((progress) => {
    if (progress.phase === 'started') {
      isSyncing.value = true;
      syncMessageIsError.value = false;
    } else if (progress.phase === 'progress') {
      syncMessage.value = progress.error || progress.message || '';
      void loadDatabaseStatus();
    } else if (progress.phase === 'completed' || progress.phase === 'skipped') {
      isSyncing.value = false;
      syncMessage.value = '';
      syncMessageIsError.value = false;
      void loadDatabaseStatus();
    } else if (progress.phase === 'error') {
      isSyncing.value = false;
      syncMessage.value = progress.error || progress.message || '';
      syncMessageIsError.value = true;
      void loadDatabaseStatus();
    }
  });
};

const isScanningSongs = ref(false);

const triggerDatabaseSync = async (source: 'all' | 'stable' | 'lazer' = 'all'): Promise<void> => {
  isSyncing.value = true;
  syncMessageIsError.value = false;
  syncMessage.value = t('settings.database.syncing');
  try {
    await window.electronAPI.database.sync({ source, force: true });
    syncMessage.value = '';
    await loadDatabaseStatus();
  } catch (err) {
    syncMessageIsError.value = true;
    syncMessage.value = err instanceof Error ? err.message : String(err);
  } finally {
    isSyncing.value = false;
  }
};

const handleScanSongs = async (): Promise<void> => {
  isScanningSongs.value = true;
  syncMessageIsError.value = false;
  syncMessage.value = t('settings.database.scanningSongs');
  try {
    await window.electronAPI.database.scanLocalSongs();
    syncMessage.value = t('settings.database.scanSongsSuccess');
    await loadDatabaseStatus();
  } catch (err) {
    syncMessageIsError.value = true;
    syncMessage.value = err instanceof Error ? err.message : String(err);
  } finally {
    isScanningSongs.value = false;
  }
};

const handleClearCache = async (): Promise<void> => {
  syncMessageIsError.value = false;
  try {
    await window.electronAPI.database.clearDatabase();
    syncMessage.value = t('settings.database.clearSuccess');
    await loadDatabaseStatus();
  } catch (err) {
    syncMessageIsError.value = true;
    syncMessage.value = err instanceof Error ? err.message : String(err);
  }
};

const isGeneralDefault = computed(() => {
  return !osuStablePath.value && !osuLazerPath.value && locale.value === FRONTEND_DEFAULTS.LOCALE;
});

const isDownloadDefault = computed(() => {
  return (
    threadCount.value === FRONTEND_DEFAULTS.THREAD_COUNT &&
    removeFromStable.value === false &&
    removeFromLazer.value === false &&
    noVideo.value === false &&
    waitForDownloadsOnPause.value === true
  );
});

const resetGeneralSettings = async (): Promise<void> => {
  if (isResetting.value) return;
  isResetting.value = true;
  try {
    await window.electronAPI.settings.update({ osuStablePath: '', osuLazerPath: '' });
    osuStablePath.value = '';
    osuLazerPath.value = '';
    stablePathError.value = '';
    lazerPathError.value = '';
    currentLocale.value = FRONTEND_DEFAULTS.LOCALE;
    await loadDatabaseStatus();
  } catch (error) {
    console.error('Failed to reset general settings:', error);
  } finally {
    isResetting.value = false;
  }
};

const resetDownloadSettings = (): void => {
  if (isResetting.value) return;
  threadCount.value = FRONTEND_DEFAULTS.THREAD_COUNT;
  removeFromStable.value = false;
  removeFromLazer.value = false;
  noVideo.value = false;
  waitForDownloadsOnPause.value = true;
};

const confirmHoldStyle = computed(() =>
  showResetAllConfirm.value
    ? ({ '--hold-progress': `${resetHoldProgress.value}%` } as Record<string, string>)
    : undefined,
);

const clearResetHoldRaf = (): void => {
  if (resetHoldRaf !== null) {
    window.cancelAnimationFrame(resetHoldRaf);
    resetHoldRaf = null;
  }
};

const cancelResetAllHold = (): void => {
  isResetHoldActive = false;
  clearResetHoldRaf();
  if (!isResetting.value) {
    resetHoldProgress.value = 0;
  }
};

const requestResetAllConfirm = (): void => {
  if (showResetAllConfirm.value) return;
  showResetAllConfirm.value = true;
  resetHoldProgress.value = 0;
  resetFeedbackMessage.value = '';
};

const cancelResetAllConfirm = (): void => {
  showResetAllConfirm.value = false;
  cancelResetAllHold();
};

const startResetAllHold = (): void => {
  if (!showResetAllConfirm.value || isResetting.value || isResetHoldActive) return;
  isResetHoldActive = true;
  resetHoldStartedAt = performance.now();
  const tick = (now: number): void => {
    if (!isResetHoldActive || isResetting.value) return;
    const elapsed = now - resetHoldStartedAt;
    const progress = Math.min(100, (elapsed / RESET_HOLD_MS) * 100);
    resetHoldProgress.value = progress;
    if (progress >= 100) {
      resetHoldProgress.value = 100;
      isResetHoldActive = false;
      clearResetHoldRaf();
      void performResetAllSettings();
      return;
    }
    resetHoldRaf = window.requestAnimationFrame(tick);
  };
  resetHoldRaf = window.requestAnimationFrame(tick);
};

let resetReloadTimer: number | null = null;

const performResetAllSettings = async (): Promise<void> => {
  if (isResetting.value) return;
  isResetting.value = true;
  try {
    await window.electronAPI.settings.reset();

    localStorage.clear();
    sessionStorage.clear();
    locale.value = FRONTEND_DEFAULTS.LOCALE;
    document.documentElement.lang = FRONTEND_DEFAULTS.LOCALE;

    await Promise.all([loadSettings(), loadDatabaseStatus()]);
    hasBeatconnectToken.value = false;
    if (activeTab.value === 'download') {
      hasLoadedMirrors = true;
      await loadMirrorsStatus();
    } else {
      hasLoadedMirrors = false;
    }
    resetFeedbackClass.value = 'text-success';
    resetFeedbackMessage.value = t('settings.reset.success');
    showResetAllConfirm.value = false;
    resetReloadTimer = window.setTimeout(() => {
      window.location.reload();
    }, 600);
  } catch (error) {
    console.error('Failed to reset all settings:', error);
    resetFeedbackClass.value = 'text-danger';
    resetFeedbackMessage.value = t('settings.reset.failed');
  } finally {
    isResetting.value = false;
    cancelResetAllHold();
  }
};

const isInitialLoaded = ref(false);

watch([osuStablePath, osuLazerPath], () => {
  if (!isInitialLoaded.value) return;
  void loadDatabaseStatus();
});

watch(activeTab, (tab) => {
  if (tab === 'download') {
    loadMirrorsIfNeeded();
  }
});

onMounted(async () => {
  await Promise.all([loadSettings(), loadDatabaseStatus(), loadAutoDetectWarning()]);
  isInitialLoaded.value = true;
  ensureDatabaseEvents();
  loadMirrorsIfNeeded();
});

onBeforeUnmount(() => {
  clearResetHoldRaf();
  if (resetReloadTimer) {
    window.clearTimeout(resetReloadTimer);
    resetReloadTimer = null;
  }
  if (autoDetectWarningTimer) {
    window.clearTimeout(autoDetectWarningTimer);
    autoDetectWarningTimer = null;
  }
  if (unsubscribeDatabaseSync) {
    unsubscribeDatabaseSync();
    unsubscribeDatabaseSync = null;
  }
});
</script>
