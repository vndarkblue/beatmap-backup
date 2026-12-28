import type { BeatmapMirror } from '@/config/beatmapMirrors'
import type {
  ClientSourceType,
  SkinRecord,
  ScoreRecord,
  UnifiedBackupRequest_Deserialize as UnifiedBackupRequest,
  UnifiedBackupResult,
  BackupOutputTarget,
  BackupSkippedItem,
  BackupObjectKind,
  BackupSummaryMetadata,
  CollectionSyncOptions,
  RestoreInspectionResult,
  RestoreExecutionOptions,
  RestoreResult,
  LazerStagingResult,
  SkinClassification,
  SkinConflictPolicy,
  ScoreMergePolicy,
  RestoreStep1Inspection,
  RestoreStep2Inspection,
  OrphanedReplayDetail,
  InspectProgressPayload,
  ScoreBackupPreviewDto,
  ScoreBackupPreviewOptions_Deserialize as ScoreBackupPreviewOptions,
  CollectionMergeMode as TauriCollectionMergeMode
} from '../bindings/tauri'

export type {
  ClientSourceType,
  SkinRecord,
  ScoreRecord,
  UnifiedBackupRequest,
  UnifiedBackupResult,
  BackupOutputTarget,
  BackupSkippedItem,
  BackupObjectKind,
  BackupSummaryMetadata,
  CollectionSyncOptions,
  RestoreInspectionResult,
  RestoreExecutionOptions,
  RestoreResult,
  LazerStagingResult,
  SkinClassification,
  SkinConflictPolicy,
  ScoreMergePolicy,
  RestoreStep1Inspection,
  RestoreStep2Inspection,
  OrphanedReplayDetail,
  InspectProgressPayload,
  ScoreBackupPreviewDto,
  ScoreBackupPreviewOptions,
  TauriCollectionMergeMode
}

export interface AppSettings {
  osuStablePath: string
  osuStableSongsPath: string
  osuLazerPath: string
  osuLazerResolvedDataPath: string
  autoDetectWarningDismissed: boolean
  downloadThreadCount: number
  selectedMirrors: string[]
  waitForDownloadsOnPause: boolean
  downloadPath: string
  hasBeatconnectToken?: boolean
  noVideo?: boolean
  removeFromStable?: boolean
  removeFromLazer?: boolean
  skinConflictPolicy?: SkinConflictPolicy
  smartScoreMerge?: boolean
  collectionMergeMode?: TauriCollectionMergeMode
  theme?: 'dark' | 'light' | 'system'
  locale?: 'en' | 'vi' | 'ja'
}

export interface StartupAutoDetectResult {
  didUpdateStablePath: boolean
  didUpdateLazerPath: boolean
  showWarning: boolean
}

export interface MirrorStatus {
  name: string
  isOnline: boolean
  lastChecked: number
  responseTimeMs: number | null
  error?: string
  isWarpBlocked?: boolean
}

export type CollectionSource = 'stable' | 'lazer' | 'both'
export type CollectionMergeMode = 'merge' | 'split'

export interface CollectionReadErrors {
  stable?: string
  lazer?: string
}

export interface CollectionPreviewItem {
  key: string
  name: string
  source: CollectionSource
  mapCount: number
  resolvedCount: number
  pendingCount: number
  apiNotFoundCount: number
  missingLocalCount: number
}

export interface CollectionSyncStatus {
  pending: number
  resolved: number
  notFound: number
  failed: number
  missingLocal: number
  lastRunAt: number | null
  running: boolean
}

export interface CollectionPreviewResult {
  success: boolean
  collections: CollectionPreviewItem[]
  syncStatus: CollectionSyncStatus
  error?: string
  errors?: CollectionReadErrors
}

export interface CollectionExportStats {
  resolved: number
  pendingSync: number
  missingLocal: number
  apiNotFound: number
}

export type SyncSource = 'stable' | 'lazer'

export interface SyncProgressEvent {
  source: SyncSource
  phase: 'started' | 'progress' | 'completed' | 'skipped' | 'error'
  message?: string
  processed?: number
  total?: number
  durationMs?: number
  error?: string
}

export interface DatabaseSourceDetails {
  configured: boolean
  fileExists: boolean
  filePath?: string | null
  fileSizeBytes?: number | null
  lastSyncAt: number | null
  lastFileMtime: number | null
  currentFileMtime: number | null
  beatmapsetCount?: number
  beatmapCount: number
  skinCount?: number
  scoreCount?: number
  replayCount?: number
  collectionCount?: number
  isDirty: boolean
}

export interface DatabaseStatus {
  schemaVersion: number
  totals: {
    beatmapsets: number
    beatmaps: number
    collections?: number
    skins?: number
    scores?: number
    replays?: number
    databaseSizeBytes?: number
  }
  modesBreakdown?: {
    total: number
    ranked: number
    approved: number
    qualified: number
    loved: number
    pending: number
    graveyard: number
    unranked: number
    osu: number
    taiko: number
    catch: number
    mania: number
  }
  sourceBreakdown?: {
    osuDb: number
    lazerDb: number
    localScan: number
  }
  stable: DatabaseSourceDetails
  lazer: DatabaseSourceDetails
}

export interface DownloadTask {
  id: string
  queueId?: string
  beatmapsetId: string
  mirror: BeatmapMirror
  noVideo: boolean
  status: 'waiting' | 'downloading' | 'completed' | 'error'
  progress: number
  speed: number
  remainingTime: number
  error?: string
  assignedMirror?: string
  lastUsedMirror?: string
  triedMirrors?: string[]
  nextRetryAt?: number
  downloadPath?: string
  fileName?: string
  filePath?: string
  beatmapTitle?: string | null
  createdAt?: number
  updatedAt?: number
  mirrorAttemptCount?: number
  attemptCount?: number
  lastErrorAt?: number
}

export interface DownloadOptions {
  threadCount: number
  sources: string[]
  noVideo: boolean
  downloadPath?: string
  removeFromStable: boolean
  removeFromLazer: boolean
}

export interface MultiBackupProgress {
  stage: string
  current: number
  total: number
  itemName: string
  bytesWritten: number
}

export interface RestoreProgress {
  step: number
  stage: string
  current: number
  total: number
  itemName: string
  message: string
}

export interface ReplayResolutionProgress {
  current: number
  total: number
  md5: string
  resolved: boolean
  setId?: number | null
  statusMessage: string
}

export interface PathValidationResult {
  valid: boolean
  error: string | null
}

export interface QueueRuntimeState {
  hasQueue: boolean
  isPaused: boolean
  taskCount: number
  waitingCount: number
  downloadingCount: number
}

export interface RecoveryState {
  canResume: boolean
  queueId: string | null
  taskCount: number
  waitingCount: number
  downloadingCount: number
  snapshotUpdatedAt: number | null
}

export interface DownloadQueueSummary {
  total: number
  success: number
  failed: number
  downloadPath: string | null
  durationMs: number
}

export type DownloadPushEvent =
  | { event: 'tasksAdded'; data: DownloadTask[] }
  | { event: 'tasksUpdated'; data: DownloadTask[] }
  | { event: 'taskUpdated'; data: DownloadTask }
  | { event: 'taskCompleted'; data: DownloadTask }
  | { event: 'taskError'; data: DownloadTask }
  | { event: 'queuePaused'; data: null }
  | { event: 'queueResumed'; data: null }
  | { event: 'queueCleared'; data: null }
  | { event: 'queueCompleted'; data: DownloadQueueSummary }
  | { event: 'initialState'; data: DownloadTask[] }
  | { event: 'initialStateChunk'; data: DownloadTask[] }
  | { event: 'initialStateComplete'; data: null }

export interface ExportDataOptions {
  stable: boolean
  lazer: boolean
  includeBeatmaps?: boolean
  backupOnlineIds?: boolean
  backupLocalBeatmaps?: boolean
  packageAllBeatmaps?: boolean
  selectedSetIds?: number[] | null
  backupByCollection?: boolean
  filterBeatmapsByCollections?: boolean
  collectionMergeMode?: CollectionMergeMode
  selectedCollections?: string[]
}

export interface ExportDataResult {
  success: boolean
  count: number
  outputPath: string
  warnings?: BackupSkippedItem[]
  stats?: CollectionExportStats
  local?: {
    count: number
    outputPath: string
    skipped: {
      withBeatmapsetId: number
      withoutOsuFile: number
      withoutMatchingCollectionMd5: number
    }
  }
  localLazer?: {
    count: number
    outputPath: string
    skipped: {
      noExportableFiles: number
      totalMissingFiles: number
    }
  }
  error?: string
}

export interface ExportEstimateResult {
  count: number
  estimatedBytes: number
  localCount?: number
  onlineBytes?: number
  localBytes?: number
}

export interface PreviewCollectionOptions {
  stable: boolean
  lazer: boolean
  mergeMode: CollectionMergeMode
}

export interface ManualSyncResult {
  success: boolean
  executed?: boolean
  reason?: 'running' | 'cooldown'
  retryAfterMs?: number
  error?: string
  status?: CollectionSyncStatus
}

export interface LocalExportProgress {
  current: number
  total: number
  percent: number
  currentBeatmap?: string
}

export type AppDistributionType =
  | 'win-installer'
  | 'win-portable'
  | 'linux-appimage'
  | 'linux-other'

export interface UpdateCheckResult {
  hasUpdate: boolean
  currentVersion: string
  latestVersion?: string
  releaseNotes?: string
  releaseDate?: string
  distributionType: AppDistributionType
  downloadUrl?: string
  error?: string
}

export interface UpdateDownloadProgress {
  percent: number
  bytesPerSecond: number
  transferred: number
  total: number
}

export type UpdatePushEvent =
  | { event: 'checking'; data: null }
  | { event: 'updateAvailable'; data: UpdateCheckResult }
  | {
      event: 'updateNotAvailable'
      data: { currentVersion: string; distributionType: AppDistributionType }
    }
  | { event: 'downloadProgress'; data: UpdateDownloadProgress }
  | { event: 'updateDownloaded'; data: { version: string } }
  | { event: 'error'; data: { message: string } }

export interface ElectronApi {
  settings: {
    get: () => Promise<AppSettings>
    update: (patch: Partial<AppSettings>) => Promise<{ success: boolean }>
    reset: () => Promise<{ success: boolean }>
    validatePath: (
      target: 'stable' | 'lazer' | 'download',
      customPath?: string
    ) => Promise<PathValidationResult>
    getAutoDetectStatus: () => Promise<StartupAutoDetectResult>
    hasBeatconnectToken: () => Promise<boolean>
    setBeatconnectToken: (token: string) => Promise<{ success: boolean }>
  }
  download: {
    start: (payload: {
      filePath: string
      options: DownloadOptions
      downloadPath?: string
      setIds?: number[]
      setMetadata?: Array<{ id: number; title: string; artist: string; creator: string }>
    }) => Promise<{ success: boolean; message?: string; enqueuedCount?: number }>
    control: (action: 'pause' | 'resume' | 'stop') => Promise<{ success: boolean }>
    getState: () => Promise<{
      runtime: QueueRuntimeState
      recovery: RecoveryState
    }>
    handleRecovery: (action: 'resume' | 'discard') => Promise<{ success: boolean }>
    getTasks: () => Promise<DownloadTask[]>
    retryFailed: () => Promise<{ success: boolean; count: number }>
    clearQueue: () => Promise<{ success: boolean }>
    exportFailedBackup: () => Promise<{
      success: boolean
      count?: number
      filePath?: string
      warnings?: BackupSkippedItem[]
      error?: string
    }>
    onEvent: (listener: (event: DownloadPushEvent) => void) => () => void
  }
  database: {
    getStatus: () => Promise<DatabaseStatus>
    sync: (options?: {
      source?: 'stable' | 'lazer' | 'all'
      force?: boolean
    }) => Promise<{ success: boolean }>
    scanLocalSongs: (songsDir?: string) => Promise<{ success: boolean }>
    clearDatabase: () => Promise<{ success: boolean }>
    syncCollections: (options?: CollectionSyncOptions) => Promise<ManualSyncResult>
    filterBeatmaps: (filter: Record<string, unknown>) => Promise<unknown>
    exportFilteredBackup: (
      filter: Record<string, unknown>
    ) => Promise<{
      success: boolean
      count?: number
      filePath?: string
      warnings?: BackupSkippedItem[]
      error?: string
    }>
    onSyncProgress: (listener: (progress: SyncProgressEvent) => void) => () => void
  }
  backup: {
    previewCollections: (options: PreviewCollectionOptions) => Promise<CollectionPreviewResult>
    estimate: (options: ExportDataOptions) => Promise<ExportEstimateResult>
    export: (options: ExportDataOptions) => Promise<ExportDataResult>
    onLocalExportProgress: (listener: (progress: LocalExportProgress) => void) => () => void
  }
  multiBackup: {
    getCachedSkins: () => Promise<SkinRecord[]>
    scanSkins: (clientType: ClientSourceType, clientPath: string) => Promise<SkinRecord[]>
    scanScores: (clientType: ClientSourceType, clientPath: string) => Promise<ScoreRecord[]>
    previewScoreScope: (options: ScoreBackupPreviewOptions) => Promise<ScoreBackupPreviewDto>
    runUnified: (request: UnifiedBackupRequest) => Promise<UnifiedBackupResult>
    cancelExport: () => Promise<void>
    onProgress: (listener: (progress: MultiBackupProgress) => void) => () => void
  }
  restore: {
    inspectBundle: (
      bundlePath: string,
      targetClient: ClientSourceType,
      targetPath: string
    ) => Promise<RestoreInspectionResult>
    executeStable: (
      bundlePath: string,
      stablePath: string,
      options: RestoreExecutionOptions
    ) => Promise<RestoreResult>
    stageLazer: (
      bundlePath: string,
      stagingPath: string,
      options: RestoreExecutionOptions
    ) => Promise<LazerStagingResult>
    triggerLazerImport: (lazerExecutablePath: string, filePaths: string[]) => Promise<number>
    onInspectProgress: (
      listener: (progress: InspectProgressPayload) => void
    ) => () => void
    onProgress: (listener: (progress: RestoreProgress) => void) => () => void
    onReplayResolutionProgress: (
      listener: (progress: ReplayResolutionProgress) => void
    ) => () => void
  }
  system: {
    selectDirectory: () => Promise<string>
    selectBackupFile: () => Promise<string>
    openPath: (targetPath: string) => Promise<string>
    openExternal: (url: string) => Promise<void>
    showItemInFolder: (targetPath: string) => Promise<boolean>
    getMirrorsStatus: () => Promise<MirrorStatus[]>
    openLogFolder: () => Promise<string>
    getDiagnosticInfo: () => Promise<string>
    reportRendererError: (payload: { message: string; stack?: string; component?: string }) => void
  }
  updater: {
    getAppVersion: () => Promise<string>
    getDistributionType: () => Promise<AppDistributionType>
    getLastCheckResult: () => Promise<UpdateCheckResult | null>
    getUpdateState: () => Promise<{
      isChecking: boolean
      isDownloading: boolean
      isDownloaded: boolean
    }>
    checkForUpdates: () => Promise<UpdateCheckResult>
    downloadUpdate: () => Promise<{ success: boolean; message?: string }>
    installUpdate: () => void
    openReleasePage: (version?: string) => Promise<void>
    downloadLinuxAppImage: (version?: string) => Promise<{ success: boolean; message?: string }>
    showInstallConfirm: (options: {
      title: string
      message: string
      detail?: string
      confirmLabel: string
      cancelLabel: string
    }) => Promise<boolean>
    onEvent: (listener: (event: UpdatePushEvent) => void) => () => void
  }
  windowControls: {
    minimize: () => void
    maximize: () => void
    close: () => void
    isMaximized: () => Promise<boolean>
    onMaximizeChange: (listener: (isMaximized: boolean) => void) => () => void
  }
}
