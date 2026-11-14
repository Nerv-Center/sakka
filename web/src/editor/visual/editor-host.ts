/** What a page hosting the writing editor supplies to it. The host owns the document and its storage; these types carry no host concepts. */
import type { Ref } from 'vue'
import type { PreviewState } from './tiptap-presentation'

/** A compiled preview of the whole document; the host decides how it is compiled. */
export type EditorPreview = { readonly state: Readonly<Ref<PreviewState>>; readonly html: Readonly<Ref<string>>; compile(): unknown; setEnabled(enabled: boolean): void }

/** How pasted rich text enters the writing view. */
export type PasteMode = 'formatted' | 'plain'
