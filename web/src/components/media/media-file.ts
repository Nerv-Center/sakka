// Formatting and file-kind helpers shared by the media page and its components.
import { classifyMedia } from '@/utils/mediaTypes'

/** The 1024-based unit a size is shown in: KB from 1024 bytes, MB from 1 MiB, GB from 1 GiB; null below 1024 bytes. */
function sizeUnit(bytes: number): { bytes: number; name: string } | null {
  if (bytes < 1024) return null
  if (bytes < 1024 * 1024) return { bytes: 1024, name: 'KB' }
  if (bytes >= 1024 ** 3) return { bytes: 1024 ** 3, name: 'GB' }
  return { bytes: 1024 * 1024, name: 'MB' }
}

export function formatSize(bytes: number): string {
  const unit = sizeUnit(bytes)
  return unit ? `${(bytes / unit.bytes).toFixed(1)} ${unit.name}` : `${bytes} B`
}

/** As `formatSize`, with the figure cut to one decimal rather than rounded, so a total just under a limit never reads as the limit. */
export function formatSizeDown(bytes: number): string {
  const unit = sizeUnit(bytes)
  return unit ? `${(Math.floor((bytes * 10) / unit.bytes) / 10).toFixed(1)} ${unit.name}` : `${bytes} B`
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
