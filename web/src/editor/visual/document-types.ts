import type { EditorForm } from '../editor-form'
import type { LocalRevision, RawEdit } from './types'

/** Semantic fields; the original header remains the persistence base. */
export type PostEditableMetadata = Pick<EditorForm, 'title' | 'tags' | 'summary' | 'byline' | 'draft' | 'date'
  | 'publishAt' | 'visibility' | 'sticky' | 'parentCategory' | 'parentSlug' | 'license' | 'cover'>
export type SavedRevision = string
export type TableSnapshotV1 = { id: string; csvUtf8: string; sha256: string; fetchedAt: string }
export type TableBindingV1 = {
  version: 1; id: string; connectionId: string; connectionRevision: SavedRevision
  resolution: 'linked' | 'unresolved'; snapshot: TableSnapshotV1
}
export type RawSelection = { anchor: number; head: number; affinity: 'before' | 'after' }
export type DocumentDraft = {
  frontmatter: { raw: string; bodySeparator: string }
  metadata: PostEditableMetadata; body: string; tableSources: TableBindingV1[]
}
export type DocumentEnvelope = { metadata?: Partial<PostEditableMetadata>; tableSources?: TableBindingV1[] }
export type DocumentTransaction = {
  baseRevision: LocalRevision
  origin: 'source' | 'visual' | 'toolbar' | 'paste' | 'metadata' | 'refresh'
  edits: RawEdit[]; envelope?: DocumentEnvelope
  /** Selection in the immutable base, mapped through all edits atomically. */
  selection: RawSelection
  /** Optional explicit caret/range in the resulting raw UTF-8 body, for snippets and LSP edits. */
  selectionAfter?: RawSelection
  /** Stable block identity for typing; use a unique value for isolated composition commits. */
  historyGroup: string
}
export type SourceSnapshot = { revision: LocalRevision; document: DocumentDraft }
export type AppliedTransaction = SourceSnapshot & {
  kind: 'applied'; beforeRevision: LocalRevision
  origin: DocumentTransaction['origin'] | 'undo' | 'redo'
  edits: RawEdit[]; inverseEdits: RawEdit[]
  envelope: { before: DocumentEnvelope; after: DocumentEnvelope }
  selectionBefore: RawSelection; selectionAfter: RawSelection
  historyGroup: string
}
export type EditRejected = { kind: 'rejected'; revision: LocalRevision
  code: 'stale_revision' | 'invalid_boundary' | 'source_mismatch' | 'unsupported_edit' | 'limit' }
export interface SourceSession {
  snapshot(): SourceSnapshot
  transact(tx: DocumentTransaction): AppliedTransaction | EditRejected
  undo(): AppliedTransaction | undefined
  redo(): AppliedTransaction | undefined
  subscribe(listener: (change: AppliedTransaction) => void): () => void
  closeHistoryGroup(): void
  /** Rebase an acknowledged persistence header without changing logical state/history. */
  rebaseFrontmatter(expectedRaw: string, next: DocumentDraft['frontmatter']): boolean
}
export type InvalidBoundary = { code: 'invalid_boundary' }
export interface SourceCoordinates {
  rawByteToUtf16(offset: number): number | InvalidBoundary
  rawUtf16ToByte(offset: number): number | InvalidBoundary
  rawByteToView(offset: number): number | InvalidBoundary
  viewToRawByte(offset: number): number | InvalidBoundary
  paragraphSeparator(rawByte: number): string | InvalidBoundary
}
