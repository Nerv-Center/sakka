export type MediaCategory = 'image' | 'video' | 'audio' | 'document' | 'font' | 'archive' | 'other'

const EXT_MAP: Record<string, MediaCategory> = {
  // Images
  jpg: 'image', jpeg: 'image', png: 'image', gif: 'image',
  webp: 'image', svg: 'image', ico: 'image', avif: 'image',
  bmp: 'image', tiff: 'image', tif: 'image',
  // Video
  mp4: 'video', webm: 'video', ogv: 'video', mov: 'video',
  // Audio
  mp3: 'audio', ogg: 'audio', wav: 'audio', flac: 'audio',
  aac: 'audio', m4a: 'audio',
  // Documents
  pdf: 'document',
  // Fonts
  woff: 'font', woff2: 'font', ttf: 'font', otf: 'font', eot: 'font',
  // Archives
  zip: 'archive', tar: 'archive', gz: 'archive',
}

export function fileExtension(filename: string): string {
  const dot = filename.lastIndexOf('.')
  return dot >= 0 ? filename.slice(dot + 1).toLowerCase() : ''
}

export function classifyMedia(filename: string): MediaCategory {
  return EXT_MAP[fileExtension(filename)] ?? 'other'
}

export function mediaIcon(category: MediaCategory): string {
  switch (category) {
    case 'image':    return 'i-carbon-image'
    case 'video':    return 'i-carbon-video'
    case 'audio':    return 'i-carbon-music'
    case 'document': return 'i-carbon-document-pdf'
    case 'font':     return 'i-carbon-text-font'
    case 'archive':  return 'i-carbon-zip'
    default:         return 'i-carbon-document'
  }
}

export function isImageFile(filename: string): boolean {
  return classifyMedia(filename) === 'image'
}

export function isPreviewable(filename: string): boolean {
  const cat = classifyMedia(filename)
  return cat === 'image' || cat === 'video' || cat === 'audio'
}
