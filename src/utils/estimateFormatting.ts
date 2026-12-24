export const formatBytes = (bytes: number): string => {
  if (bytes <= 0) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB']
  const exp = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1)
  return `${(bytes / Math.pow(1024, exp)).toFixed(exp === 0 ? 0 : 2)} ${units[exp]}`
}

export interface EstimateFormatOptions {
  backupOnlineIds: boolean
  backupLocalBeatmaps: boolean
  onlineCount?: number
  estimatedBytes?: number
  onlineBytes?: number
  localBytes?: number
  localCount?: number | null
}

export type TranslateFn = (key: string, named?: Record<string, unknown>) => string

export function formatEstimateMessage(options: EstimateFormatOptions, t: TranslateFn): string {
  const estimateParts: string[] = []
  if (options.backupOnlineIds && options.onlineCount != null) {
    const onlineSize =
      options.onlineBytes != null
        ? options.onlineBytes
        : options.backupLocalBeatmaps
          ? 0
          : (options.estimatedBytes ?? 0)
    estimateParts.push(
      t('backup.onlineEstimate', {
        count: options.onlineCount,
        size: formatBytes(onlineSize)
      })
    )
  }
  if (options.backupLocalBeatmaps && options.localCount != null) {
    const localSize =
      options.localBytes != null
        ? options.localBytes
        : options.backupOnlineIds
          ? Math.max(0, (options.estimatedBytes ?? 0) - (options.onlineBytes ?? 0))
          : (options.estimatedBytes ?? 0)
    estimateParts.push(
      t('backup.localEstimate', {
        count: options.localCount,
        size: formatBytes(localSize)
      })
    )
  }
  return estimateParts.length > 0
    ? t('backup.estimatePrefix', { details: estimateParts.join(' · ') })
    : ''
}
