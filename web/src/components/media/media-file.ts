// Formatting and file-kind helpers shared by the media page and its components.
import { classifyMedia } from '@/utils/mediaTypes'

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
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
