// Formatting and file-kind helpers shared by the media page and its components.
import { classifyMedia } from '@/utils/mediaTypes'

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

/** As `formatSize`, with the figure cut to one decimal rather than rounded, so a total just under a limit never reads as the limit. */
export function formatSizeDown(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  const unit = bytes < 1024 * 1024 ? 1024 : bytes >= 1024 ** 3 ? 1024 ** 3 : 1024 * 1024
  const name = unit === 1024 ? 'KB' : unit === 1024 ** 3 ? 'GB' : 'MB'
  return `${(Math.floor((bytes * 10) / unit) / 10).toFixed(1)} ${name}`
}

export function isImage(name: string): boolean {
  return classifyMedia(name) === 'image'
}

export function isVideo(name: string): boolean {
  return classifyMedia(name) === 'video'
}

export function isSystemFile(name: string): boolean {
  return name.startsWith('_meta/')
}
