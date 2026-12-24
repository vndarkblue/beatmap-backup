import type { DownloadTask } from '@/preload/electronApiTypes'

export function getStatusIcon(status: string): string {
  switch (status) {
    case 'waiting':
      return '$clockOutline'
    case 'downloading':
      return '$download'
    case 'completed':
      return '$checkCircle'
    case 'error':
      return '$alertCircle'
    default:
      return '$helpCircle'
  }
}

export function getStatusColor(status: string): string {
  switch (status) {
    case 'waiting':
      return 'grey'
    case 'downloading':
      return 'primary'
    case 'completed':
      return 'success'
    case 'error':
      return 'error'
    default:
      return 'grey'
  }
}

export function getStatusText(status: string, t: (key: string) => string): string {
  switch (status) {
    case 'waiting':
      return t('download.manager.status.waiting')
    case 'downloading':
      return t('download.manager.status.downloading')
    case 'completed':
      return t('download.manager.status.completed')
    case 'error':
      return t('download.manager.status.error')
    default:
      return status
  }
}

export function formatSpeed(bytesPerSec: number): string {
  if (!bytesPerSec || bytesPerSec <= 0) return '0\u00A0KB/s'
  const kbps = bytesPerSec / 1024
  if (kbps < 1024) return `${kbps.toFixed(1)}\u00A0KB/s`
  return `${(kbps / 1024).toFixed(1)}\u00A0MB/s`
}

export function formatTime(seconds: number): string {
  if (!seconds || seconds <= 0) return '0s'
  if (seconds < 60) return `${Math.round(seconds)}s`
  const minutes = Math.floor(seconds / 60)
  const remainingSeconds = Math.round(seconds % 60)
  if (minutes < 60) return `${minutes}m\u00A0${remainingSeconds}s`
  const hours = Math.floor(minutes / 60)
  const remainingMinutes = minutes % 60
  return `${hours}h\u00A0${remainingMinutes}m`
}

export function getDownloadFileName(file: DownloadTask): string {
  return file.fileName || `${file.beatmapsetId}.osz`
}
