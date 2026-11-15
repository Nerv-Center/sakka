/** What a page hosting the writing editor supplies to it. The host owns the document and its storage; these types carry no host concepts. */
import type { Ref } from 'vue'
import type { PreviewState } from './tiptap-presentation'

/** A compiled preview of the whole document; the host decides how it is compiled. */
export type EditorPreview = { readonly state: Readonly<Ref<PreviewState>>; readonly html: Readonly<Ref<string>>; compile(): unknown; setEnabled(enabled: boolean): void }

/** How pasted rich text enters the writing view. */
export type PasteMode = 'formatted' | 'plain'

export type MediaKind = 'image' | 'video'
/** A file in the host's media library; `name` is how the document refers to it. */
export type MediaItem = { name: string; url: string; size: number; kind: MediaKind }
/** A file to add to the host's media library; without a name the host chooses one. */
export type MediaUpload = { file: File; name?: string; onProgress?(loaded: number, total: number): void }
export type MediaUploadErrorCode = 'too_large' | 'signed_out' | 'name_taken' | 'unsupported_type' | 'no_response' | 'server'
/** Why an upload failed; `detail` is the server's message when the code alone does not say. */
export class MediaUploadError extends Error {
  constructor(readonly code: MediaUploadErrorCode, readonly detail?: string) {
    super(detail ? `${code}: ${detail}` : code)
    this.name = 'MediaUploadError'
  }
}
/** How the writing view finds the media a document refers to. Every call stops waiting when its signal aborts. */
export interface EditorMediaOperations {
  list(kind: MediaKind, signal?: AbortSignal): Promise<MediaItem[]>
  /** The URL to show for a source as written in the document; undefined when the library has no such file. Rejects when the host cannot tell or will not load it. */
  resolve(name: string, signal?: AbortSignal): Promise<string | undefined>
  /** The title of a YouTube video, when the host can find it without the view contacting YouTube. */
  videoTitle?(videoId: string, signal?: AbortSignal): Promise<string | undefined>
  /** Adds a file to the library. The item carries the name the host stored, which can differ from the one asked for. An abort rejects with the abort reason; every other failure is a MediaUploadError. */
  upload(request: MediaUpload, signal?: AbortSignal): Promise<MediaItem>
}
