import { ref, computed, watch, type Ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { commands, type CollectionMergeMode, type SkinConflictPolicy } from '@/bindings/tauri'
import type {
  RestoreExecutionOptions,
  RestoreInspectionResult
} from '@/preload/electronApiTypes'

export interface Phase2RestorePlan {
  bundlePath: string
  displayName: string
  targetClient: 'stable' | 'lazer'
  osuStablePath: string
  osuLazerPath: string
  downloadPath: string
  includeBeatmaps: boolean
  includeSkins: boolean
  includeScores: boolean
  includeCollections: boolean
}

export interface UseRestoreWizardDeps {
  skinConflictPolicy: Ref<SkinConflictPolicy>
  smartScoreMerge: Ref<boolean>
  collectionMergeMode: Ref<CollectionMergeMode>
  threadCount: Ref<number>
  selectedSources: Ref<string[]>
  removeFromStable: Ref<boolean>
  removeFromLazer: Ref<boolean>
  noVideo: Ref<boolean>
  showDownloadManager: Ref<boolean>
  totalFiles: Ref<number>
  completedDownloadPath: Ref<string>
}

export function useRestoreWizard(deps: UseRestoreWizardDeps) {
  const { t } = useI18n()
  const router = useRouter()

  const selectedPath = ref('')
  const selectedName = ref('')
  const isInspecting = ref(false)
  const inspectPercent = ref<number | undefined>(undefined)
  const inspectStageText = ref('')
  const inspectDetailText = ref('')
  const inspectionError = ref('')
  const restoreInspection = ref<RestoreInspectionResult | null>(null)
  const showOrphanedDialog = ref(false)
  const quarantinedFolderPath = ref<string | undefined>(undefined)

  const targetClient = ref<'stable' | 'lazer'>('stable')
  const includeBeatmaps = ref(true)
  const includeSkins = ref(true)
  const includeScores = ref(true)
  const includeCollections = ref(true)

  const downloadPath = ref('')
  const osuStablePath = ref('')
  const osuLazerPath = ref('')
  const isOsuRunning = ref(false)
  const runningProcessName = ref('')

  const isExecutingRestore = ref(false)
  const restorePercent = ref<number | undefined>(undefined)
  const restoreStageText = ref('')
  const restoreDetailText = ref('')
  const restoreSuccessMessage = ref('')
  const restoreErrorMessage = ref('')
  const lastLazerStagingDir = ref('')
  const lastRestoreQuarantinedCount = ref(0)
  const pendingPhase2Restore = ref(false)
  const phase2Plan = ref<Phase2RestorePlan | null>(null)

  const hasAnyObjectSelected = computed(() => {
    return (
      includeBeatmaps.value ||
      includeSkins.value ||
      includeScores.value ||
      includeCollections.value
    )
  })

  const requiresStableTargetPath = computed(() => {
    if (!restoreInspection.value || targetClient.value !== 'stable') return false
    return (
      includeSkins.value ||
      includeScores.value ||
      includeCollections.value ||
      (includeBeatmaps.value && restoreInspection.value.step1.bundledOszCount > 0)
    )
  })

  const goToSettings = (): void => {
    void router.push('/settings')
  }

  const openPathInShell = async (targetPath: string): Promise<void> => {
    if (!targetPath) return
    try {
      await window.electronAPI.system.openPath(targetPath)
    } catch (err) {
      console.error('Failed to open path:', err)
    }
  }

  const checkOsuLock = async (): Promise<void> => {
    if (targetClient.value !== 'stable') {
      isOsuRunning.value = false
      return
    }
    try {
      const res = await commands.checkOsuRunning(osuStablePath.value || null)
      if (res.status === 'ok') {
        isOsuRunning.value = res.data.running
        runningProcessName.value = res.data.processName || 'osu!.exe'
      } else {
        isOsuRunning.value = false
      }
    } catch {
      isOsuRunning.value = false
    }
  }

  const getLocalizedRestoreStage = (stage: string): string => {
    switch (stage) {
      case 'beatmaps':
        return t('restore.guided.restoringStageBeatmaps')
      case 'skins':
        return t('restore.guided.restoringStageSkins')
      case 'replays':
        return t('restore.guided.restoringStageReplays')
      case 'scores':
        return t('restore.guided.restoringStageScores')
      case 'collections':
        return t('restore.guided.restoringStageCollections')
      default:
        return t('restore.guided.restoringStable')
    }
  }

  const shouldRunPhase2 = (plan: Phase2RestorePlan): boolean => {
    if (plan.includeSkins || plan.includeScores || plan.includeCollections) {
      return true
    }
    if (!plan.includeBeatmaps) {
      return false
    }
    if (restoreInspection.value && restoreInspection.value.step1.bundledOszCount > 0) {
      return true
    }
    if (plan.targetClient === 'stable') {
      return Boolean(plan.osuStablePath.trim())
    }
    return Boolean(plan.osuLazerPath.trim())
  }

  const inspectTarget = async (
    path: string,
    displayName: string,
    options?: { preserveFeedback?: boolean }
  ): Promise<void> => {
    selectedPath.value = path
    selectedName.value = displayName
    isInspecting.value = true
    inspectionError.value = ''
    if (!options?.preserveFeedback) {
      restoreInspection.value = null
      quarantinedFolderPath.value = undefined
      restoreSuccessMessage.value = ''
      restoreErrorMessage.value = ''
      lastLazerStagingDir.value = ''
      lastRestoreQuarantinedCount.value = 0
    }
    inspectPercent.value = undefined
    inspectStageText.value = t('restore.inspecting')
    inspectDetailText.value = ''

    let unlisten: (() => void) | null = null
    if (window.electronAPI.restore?.onInspectProgress) {
      unlisten = window.electronAPI.restore.onInspectProgress((p) => {
        console.debug('[Inspect Bundle Progress]', p)
        if (p.total > 0 && p.stage !== 'manifest') {
          inspectPercent.value = Math.min(100, Math.round((p.current / p.total) * 100))
        } else {
          inspectPercent.value = undefined
        }

        if (p.stage === 'manifest') {
          inspectStageText.value = t('restore.inspectingManifest')
          inspectDetailText.value = p.message
        } else if (p.stage === 'installed_scan') {
          inspectStageText.value = t('restore.inspectingInstalled', {
            current: p.current.toLocaleString(),
            total: p.total.toLocaleString()
          })
          inspectDetailText.value = p.message
        } else if (p.stage === 'inspecting_osz') {
          inspectStageText.value = t('restore.inspectingOsz', {
            current: p.current.toLocaleString(),
            total: p.total.toLocaleString()
          })
          inspectDetailText.value = p.message
        } else if (p.stage === 'checking_replays') {
          inspectStageText.value = t('restore.inspectingReplays')
          inspectDetailText.value = p.message
        } else {
          inspectStageText.value = t('restore.inspecting')
          inspectDetailText.value = p.message
        }
      })
    }

    try {
      const inspection = await window.electronAPI.restore.inspectBundle(
        path,
        targetClient.value,
        targetClient.value === 'stable' ? osuStablePath.value : osuLazerPath.value
      )
      restoreInspection.value = inspection
      if (
        targetClient.value === 'stable' &&
        osuStablePath.value &&
        inspection.step2.replaysMissingMd5 > 0
      ) {
        const cleanRoot = osuStablePath.value.replace(/[\\/]+$/, '')
        quarantinedFolderPath.value = `${cleanRoot}/Orphaned_Replays`
      }

      if (!options?.preserveFeedback) {
        includeBeatmaps.value = inspection.step1.totalSets > 0
        includeSkins.value = inspection.step2.skinsTotal > 0
        includeScores.value = inspection.step2.scoresTotal > 0 || inspection.step2.replaysTotal > 0
        includeCollections.value = inspection.step2.collectionsTotal > 0
      }
    } catch (err: unknown) {
      console.error('Inspection failed:', err)
      inspectionError.value = err instanceof Error ? err.message : String(err)
    } finally {
      unlisten?.()
      isInspecting.value = false
      inspectPercent.value = undefined
      inspectStageText.value = ''
      inspectDetailText.value = ''
    }
  }

  const executePhase2Restore = async (plan: Phase2RestorePlan): Promise<void> => {
    isExecutingRestore.value = true
    restorePercent.value = undefined
    restoreStageText.value = t('restore.guided.restoringStable')
    restoreDetailText.value = ''
    restoreSuccessMessage.value = ''
    restoreErrorMessage.value = ''
    lastLazerStagingDir.value = ''
    lastRestoreQuarantinedCount.value = 0

    let unlistenProgress: (() => void) | null = null
    if (window.electronAPI.restore?.onProgress) {
      unlistenProgress = window.electronAPI.restore.onProgress((p) => {
        restorePercent.value =
          p.total > 0 ? Math.min(100, Math.round((p.current / p.total) * 100)) : undefined
        restoreStageText.value = getLocalizedRestoreStage(p.stage)
        restoreDetailText.value = p.itemName || p.message
      })
    }

    let succeeded = false
    try {
      const options: RestoreExecutionOptions = {
        restoreBeatmaps: plan.includeBeatmaps,
        restoreSkins: plan.includeSkins,
        skinConflictPolicy: deps.skinConflictPolicy.value,
        restoreScores: plan.includeScores,
        scoreMergePolicy: deps.smartScoreMerge.value ? 'smart_merge_deduplicate' : 'keep_all',
        restoreCollections: plan.includeCollections,
        collectionMergeMode: deps.collectionMergeMode.value,
        downloadedOszDir: plan.downloadPath.trim() ? plan.downloadPath.trim() : null
      }

      if (plan.targetClient === 'stable') {
        const res = await window.electronAPI.restore.executeStable(
          plan.bundlePath,
          plan.osuStablePath,
          options
        )
        lastRestoreQuarantinedCount.value = res.replaysQuarantined
        if (res.orphanedReportPath) {
          quarantinedFolderPath.value = res.orphanedReportPath.replace(
            /[\\/]orphaned_replays_report\.json$/i,
            ''
          )
        }
        restoreSuccessMessage.value = t('restore.guided.restoreSuccessDetail', {
          beatmaps: res.beatmapsRestored,
          skins: res.skinsRestored,
          scores: res.scoresRestored,
          replays: res.replaysRestored,
          collections: res.collectionsRestored
        })
        succeeded = true
      } else {
        const baseStagingRoot = (plan.osuLazerPath || plan.downloadPath).replace(/[\\/]+$/, '')
        const isWin = navigator.userAgent.toLowerCase().includes('windows')
        const sep = isWin ? '\\' : '/'
        const stagingDir = baseStagingRoot
          ? `${baseStagingRoot}${sep}Restore_Staging`
          : 'Restore_Staging'

        const stageRes = await window.electronAPI.restore.stageLazer(
          plan.bundlePath,
          stagingDir,
          options
        )
        lastLazerStagingDir.value = stageRes.stagingDir
        const allFiles = [
          ...stageRes.stagedBeatmaps,
          ...stageRes.stagedSkins,
          ...stageRes.stagedReplays
        ]
        if (stageRes.stagedCollectionPath) {
          allFiles.push(stageRes.stagedCollectionPath)
        }

        const cleanLazerPath = plan.osuLazerPath.replace(/[\\/]+$/, '')
        const lazerExe =
          cleanLazerPath.endsWith('.exe') ||
          cleanLazerPath.endsWith('.AppImage') ||
          cleanLazerPath.endsWith('/osu!') ||
          cleanLazerPath.endsWith('/osu-lazer')
            ? cleanLazerPath
            : isWin
              ? `${cleanLazerPath}\\osu!.exe`
              : `${cleanLazerPath}/osu!`

        if (allFiles.length > 0) {
          try {
            const dispatched = await window.electronAPI.restore.triggerLazerImport(
              lazerExe,
              allFiles
            )
            restoreSuccessMessage.value = t('restore.guided.lazerBatchImportSuccess', {
              count: dispatched
            })
          } catch (cliErr) {
            if (!plan.osuLazerPath.trim()) {
              restoreSuccessMessage.value = t('restore.guided.lazerBatchImportSuccess', {
                count: 0
              })
            } else {
              throw cliErr
            }
          }
        } else {
          restoreSuccessMessage.value = t('restore.guided.lazerBatchImportSuccess', {
            count: 0
          })
        }
        succeeded = true
      }
    } catch (err: unknown) {
      console.error('Restore Phase 2 failed:', err)
      restoreErrorMessage.value = err instanceof Error ? err.message : String(err)
    } finally {
      unlistenProgress?.()
      isExecutingRestore.value = false
      restorePercent.value = undefined
      restoreStageText.value = ''
      restoreDetailText.value = ''
    }

    if (succeeded && selectedPath.value === plan.bundlePath) {
      await inspectTarget(plan.bundlePath, plan.displayName, { preserveFeedback: true })
    }
  }

  const handleProceedPhase2Now = async (): Promise<void> => {
    if (!phase2Plan.value) return
    const plan: Phase2RestorePlan = {
      ...phase2Plan.value,
      downloadPath: deps.completedDownloadPath.value || phase2Plan.value.downloadPath
    }
    pendingPhase2Restore.value = false
    phase2Plan.value = null
    try {
      await window.electronAPI.download.clearQueue()
    } catch {
      deps.showDownloadManager.value = false
    }
    await executePhase2Restore(plan)
  }

  const handleFileSelect = async (): Promise<void> => {
    try {
      const filePath = await window.electronAPI.system.selectBackupFile()
      if (filePath) {
        const fileName = filePath.split(/[\\/]/).pop() || filePath
        await inspectTarget(filePath, fileName)
      }
    } catch (error) {
      console.error('Failed to select file:', error)
      inspectionError.value = t('download.errors.getFilePath')
    }
  }

  const handleFolderSelect = async (): Promise<void> => {
    try {
      const folderPath = await window.electronAPI.system.selectDirectory()
      if (folderPath) {
        const folderName = folderPath.split(/[\\/]/).pop() || folderPath
        await inspectTarget(folderPath, folderName)
      }
    } catch (error) {
      console.error('Failed to select folder:', error)
      inspectionError.value = t('download.errors.getFilePath')
    }
  }

  const resetSelection = (): void => {
    selectedPath.value = ''
    selectedName.value = ''
    restoreInspection.value = null
    quarantinedFolderPath.value = undefined
    inspectionError.value = ''
    restoreSuccessMessage.value = ''
    restoreErrorMessage.value = ''
    lastLazerStagingDir.value = ''
    lastRestoreQuarantinedCount.value = 0
    pendingPhase2Restore.value = false
    phase2Plan.value = null
  }

  const selectDownloadPath = async (): Promise<void> => {
    const dir = await window.electronAPI.system.selectDirectory()
    if (dir) {
      downloadPath.value = dir
      void window.electronAPI.settings.update({ downloadPath: dir }).catch(() => {})
    }
  }

  const clearDownloadPath = (): void => {
    downloadPath.value = ''
    void window.electronAPI.settings.update({ downloadPath: '' }).catch(() => {})
  }

  const handleStartRestore = async (): Promise<void> => {
    if (!restoreInspection.value || !hasAnyObjectSelected.value) return

    await checkOsuLock()
    if (targetClient.value === 'stable' && isOsuRunning.value) return
    if (requiresStableTargetPath.value && !osuStablePath.value.trim()) return

    restoreSuccessMessage.value = ''
    restoreErrorMessage.value = ''
    lastLazerStagingDir.value = ''
    lastRestoreQuarantinedCount.value = 0

    const plan: Phase2RestorePlan = {
      bundlePath: selectedPath.value,
      displayName: selectedName.value,
      targetClient: targetClient.value,
      osuStablePath: osuStablePath.value,
      osuLazerPath: osuLazerPath.value,
      downloadPath: downloadPath.value,
      includeBeatmaps: includeBeatmaps.value,
      includeSkins: includeSkins.value,
      includeScores: includeScores.value,
      includeCollections: includeCollections.value
    }

    const runPhase2 = shouldRunPhase2(plan)
    const missingOnlineIds = includeBeatmaps.value
      ? restoreInspection.value.step1.missingOnlineSetIds
      : []

    if (missingOnlineIds.length > 0 && selectedPath.value) {
      console.info('[Restore] Phase 1: Starting download queue for missing beatmapsets:', {
        missingCount: missingOnlineIds.length,
        selectedPath: selectedPath.value,
        willFollowWithPhase2: runPhase2
      })

      pendingPhase2Restore.value = runPhase2
      phase2Plan.value = runPhase2 ? plan : null

      const dlRes = await window.electronAPI.download.start({
        filePath: selectedPath.value,
        options: {
          threadCount: deps.threadCount.value,
          sources: [...deps.selectedSources.value],
          removeFromStable: deps.removeFromStable.value,
          removeFromLazer: deps.removeFromLazer.value,
          noVideo: deps.noVideo.value
        },
        downloadPath: downloadPath.value || undefined,
        setIds: [...missingOnlineIds],
        setMetadata: [...(restoreInspection.value.step1.missingOnlineSets ?? [])]
      })

      console.info('[Restore] download.start returned:', dlRes)
      if (!dlRes.success) {
        pendingPhase2Restore.value = false
        phase2Plan.value = null
        restoreErrorMessage.value = dlRes.message || 'Failed to start download queue'
        return
      }

      if ((dlRes.enqueuedCount ?? deps.totalFiles.value) > 0) {
        deps.showDownloadManager.value = true
        return
      }

      console.warn('[Restore] download.start enqueued 0 tasks, proceeding directly to Phase 2')
      pendingPhase2Restore.value = false
      phase2Plan.value = null
    }

    if (runPhase2) {
      await executePhase2Restore(plan)
    }
  }

  watch(targetClient, async () => {
    await checkOsuLock()
    if (selectedPath.value && !isInspecting.value && !isExecutingRestore.value) {
      await inspectTarget(selectedPath.value, selectedName.value)
    }
  })

  return {
    selectedPath,
    selectedName,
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
    inspectTarget,
    handleFileSelect,
    handleFolderSelect,
    resetSelection,
    selectDownloadPath,
    clearDownloadPath,
    handleStartRestore
  }
}
