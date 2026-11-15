// File extensions for media, shared by the API layer and the editor.

/** The extensions `sakka.typ` draws as a video, whatever the stored content type says. Same list as `_video-exts` in sakka_helpers.typ. */
export const VIDEO_EXTENSIONS = ['.mp4', '.webm', '.mov', '.ogg', '.ogv'] as const

/** The extension, without the dot, that a media file of each content type is stored with. */
export const MEDIA_TYPE_EXTENSIONS: ReadonlyMap<string, string> = new Map([
  ['image/png', 'png'], ['image/jpeg', 'jpg'], ['image/gif', 'gif'], ['image/webp', 'webp'], ['image/avif', 'avif'], ['image/svg+xml', 'svg'],
  ['video/mp4', 'mp4'], ['video/webm', 'webm'], ['video/quicktime', 'mov'], ['video/ogg', 'ogv'],
])

/** The file extensions, without the dot, that a media upload accepts. */
export const UPLOAD_EXTENSIONS: readonly string[] = [
  ...[...MEDIA_TYPE_EXTENSIONS].filter(([type]) => type.startsWith('image/')).map(([, extension]) => extension),
  'jpeg',
  ...VIDEO_EXTENSIONS.map(extension => extension.slice(1)),
]
