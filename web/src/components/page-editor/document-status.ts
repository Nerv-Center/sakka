/** What a document editor's status line says, as a page-editor message key. */
export type DocumentStatusKey =
  | 'checkingPublication' | 'publishing' | 'publishFailed'
  | 'unsaved' | 'unpublished' | 'published' | 'unpublishedChanges'

export interface DocumentStatusInput {
  publicationUnknown: boolean
  publicationAccepted: boolean
  publicationFailed: boolean
  /** Edits not yet saved as the draft. */
  dirty: boolean
  /** The draft revision visitors see; null when the document was never published. */
  publishedRevision: number | null
  /** The saved draft's revision. */
  revision: number
}

/**
 * The status says what visitors see: nothing yet, this draft, or an older
 * version than the saved draft. A publication in flight or in doubt comes first.
 */
export function documentStatusKey(input: DocumentStatusInput): DocumentStatusKey {
  if (input.publicationUnknown) return 'checkingPublication'
  if (input.publicationAccepted) return 'publishing'
  if (input.publicationFailed) return 'publishFailed'
  if (input.dirty) return 'unsaved'
  if (input.publishedRevision === null) return 'unpublished'
  return input.publishedRevision === input.revision ? 'published' : 'unpublishedChanges'
}
