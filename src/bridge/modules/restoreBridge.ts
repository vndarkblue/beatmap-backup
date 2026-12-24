import { commands, events } from '@/bindings/tauri'
import type { ClientSourceType, RestoreExecutionOptions } from '@/bindings/tauri'
import { subscribeTauriEvent, unwrap } from '@/bridge/mappers'
import type {
  ElectronApi,
  InspectProgressPayload,
  ReplayResolutionProgress,
  RestoreProgress
} from '@/preload/electronApiTypes'

export function createRestoreBridge(): ElectronApi['restore'] {
  return {
    inspectBundle: async (
      bundlePath: string,
      targetClient: ClientSourceType,
      targetPath: string
    ) => {
      return await unwrap(
        commands.inspectRestoreBundle(bundlePath, targetClient, targetPath)
      )
    },
    executeStable: async (
      bundlePath: string,
      stablePath: string,
      options: RestoreExecutionOptions
    ) => {
      return await unwrap(
        commands.executeRestoreStable(bundlePath, stablePath, options)
      )
    },
    stageLazer: async (
      bundlePath: string,
      stagingPath: string,
      options: RestoreExecutionOptions
    ) => {
      return await unwrap(
        commands.stageRestoreLazer(bundlePath, stagingPath, options)
      )
    },
    triggerLazerImport: async (lazerExecutablePath: string, filePaths: string[]) => {
      return await unwrap(
        commands.triggerLazerImport(lazerExecutablePath, filePaths)
      )
    },
    onInspectProgress: (listener: (progress: InspectProgressPayload) => void) =>
      subscribeTauriEvent(events.inspectProgressEvent, listener),
    onProgress: (listener: (progress: RestoreProgress) => void) =>
      subscribeTauriEvent(events.restoreProgressEvent, listener),
    onReplayResolutionProgress: (
      listener: (progress: ReplayResolutionProgress) => void
    ) => subscribeTauriEvent(events.replayResolutionProgressEvent, listener)
  }
}
