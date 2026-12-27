/** What a page hosting the writing editor supplies to it. The host owns the document and its storage; these types carry no host concepts. */
import type { Ref } from 'vue'
import type { PreviewState } from './tiptap-presentation'
import type { MediaControlState } from './media-edit'

/** A compiled preview of the whole document; the host decides how it is compiled. */
export type EditorPreview = { readonly state: Readonly<Ref<PreviewState>>; readonly html: Readonly<Ref<string>>;
  /** The address of the compiled page in the site's own look, when the host renders one. */
  readonly frame?: Readonly<Ref<string>>;
  compile(): unknown; setEnabled(enabled: boolean): void }

/** How pasted rich text enters the writing view. */
export type PasteMode = 'formatted' | 'plain'

/** A selected `#media` image: its block in the writing view, its element, and its controls as that view reads them. */
export type MediaSelection = { block: number; element: HTMLElement; state: MediaControlState }

export type MediaKind = 'image' | 'video'
/**
 * A file in the host's media library; `name` is how the document refers to it.
 * `alt` and `caption` are the library's text for the file, when the item was read with them.
 */
export type MediaItem = { name: string; url: string; size: number; kind: MediaKind; alt?: string; caption?: string }
/** A file to add to the host's media library; without a name the host chooses one. The host may change a given name's extension to match the file's type. */
export type MediaUpload = { file: File; name?: string; onProgress?(loaded: number, total: number): void }
/**
 * Why an upload failed:
 * - `too_large`, `unsupported_type`: the host's own checks before any request, or a 413 or 415 from a host that sends them;
 * - `signed_out`: a 401;
 * - `user_changed`: a 401 because another user is signed in;
 * - `name_taken`: a 409 because the host has a file of that name;
 * - `timed_out`: a 504;
 * - `no_response`: a network failure;
 * - `over_limit`: a 507, with the host's message in `detail`;
 * - `server`: any other refusal, with the host's message in `detail`.
 */
export type MediaUploadErrorCode = 'too_large' | 'signed_out' | 'user_changed' | 'name_taken' | 'unsupported_type' | 'timed_out' | 'no_response' | 'over_limit' | 'server'
/** Why an upload failed; `detail` is the server's message when the code alone does not say. */
export class MediaUploadError extends Error {
  constructor(readonly code: MediaUploadErrorCode, readonly detail?: string) {
    super(detail ? `${code}: ${detail}` : code)
    this.name = 'MediaUploadError'
  }
}
/** The server's own message as the reason in a sentence that ends with its own full stop: one trailing full stop
 *  of the message is dropped, so the sentence does not end in two. */
export function serverDetailReason(detail: string): string {
  return detail.endsWith('.') ? detail.slice(0, -1) : detail
}
/** An upload total against the limit that applies to it: the account's allowance, or the site's cap. */
export type UploadUsageFigure = { scope: 'account' | 'site'; used: number; limit: number }
/** How the writing view finds the media a document refers to. Every call stops waiting when its signal aborts. */
export interface EditorMediaOperations {
  list(kind: MediaKind, signal?: AbortSignal): Promise<MediaItem[]>
  /** The URL to show for a source as written in the document; undefined when the library has no such file. Rejects when the host cannot tell or will not load it. */
  resolve(name: string, signal?: AbortSignal): Promise<string | undefined>
  /** The title of a YouTube video, when the host can find it without the view contacting YouTube. */
  videoTitle?(videoId: string, signal?: AbortSignal): Promise<string | undefined>
  /** Adds a file to the library. The item carries the name the host stored, which can differ from the one asked for. An abort rejects with the abort reason; every other failure is a MediaUploadError. An abort after the file was sent may still leave it stored on the host. */
  upload(request: MediaUpload, signal?: AbortSignal): Promise<MediaItem>
  /** The library's alt text and caption of a file, an unset value as an empty string. Rejects when the host cannot load them. */
  details?(name: string, signal?: AbortSignal): Promise<{ alt: string; caption: string }>
  /** The signed-in user's upload total against the limit that applies; undefined when no limit applies. */
  uploadUsage?(signal?: AbortSignal): Promise<UploadUsageFigure | undefined>
}
