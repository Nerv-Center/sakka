/** Exact raw UTF-8 offsets; never CodeMirror's normalized UTF-16 offsets. */
export type ByteRange = { from: number; to: number }
export type RawEdit = { range: ByteRange; expected: string; insert: string }
export type LocalRevision = number
/** Display ranges are UTF-16 positions local to a single literal run. */
export type LiteralMap = { kind: 'identity' | 'escape' | 'space'; range: ByteRange; display: ByteRange }
export type InlineMark = { kind: 'strong' | 'emphasis' | 'code' | 'link'; range: ByteRange; contentRange: ByteRange; href?: string }
export type LiteralRun = { kind: 'text'; range: ByteRange; text: string; maps: LiteralMap[]; marks: InlineMark[] }
export type InlineNode = LiteralRun | { kind: 'break'; range: ByteRange } | { kind: 'opaque'; range: ByteRange; reason: string }
export type ProjectionCapability = 'replace' | 'paragraph' | 'break' | 'heading' | 'inlineMark' | 'link'
  | 'tablePaste' | 'tableRow' | 'tableColumn' | 'tableHeader' | 'tableStyle' | 'tableDelete'
/** Absent details encode one identity-mapped paragraph and default capabilities. */
export type EditableNode = {
  kind: 'editable'; range: ByteRange; text: string
  role?: 'heading' | 'listItem' | 'quote' | 'rule' | 'table' | 'media'
  contentRange?: ByteRange; prefixRange?: ByteRange; level?: number; ordered?: boolean; number?: number
  children?: InlineNode[]; trivia?: ByteRange[]; capabilities?: ProjectionCapability[]
  table?: TableProjection
  media?: MediaDetails
  /** Set by local advancement; commands without a new source-boundary proof await a fresh CST. */
  structuralRevision?: LocalRevision
}
/** Normalized values proved by the CST; raw spelling remains in valueRange. */
export type TableStyleValue = { kind: 'none' | 'gridStroke' | 'striped' }
  | { kind: 'length'; value: string; unit: 'pt' | 'mm' | 'cm' | 'in' | 'em' }
  | { kind: 'luma'; value: string }
  | { kind: 'color'; value: string }
  | { kind: 'align'; value: 'left' | 'center' | 'right' }
export type TablePresentation = {
  name: 'stroke' | 'fill' | 'inset' | 'align' | 'gutter' | 'column-gutter' | 'row-gutter'
  range: ByteRange; valueRange: ByteRange; value: TableStyleValue; comma?: ByteRange
}
export type TableCell = {
  /** Whole content-block argument, including brackets. */
  range: ByteRange; contentRange: ByteRange; text: string
  children?: InlineNode[]; trivia?: ByteRange[]; comma?: ByteRange
  /** Local-only structural freshness; absent on worker replies. */
  structuralRevision?: LocalRevision
}
export type TableHeader = { range: ByteRange; argsRange: ByteRange; trailingComma: boolean; comma?: ByteRange }
export type TableDetails = {
  columns: number; columnsRange: ByteRange; argsRange: ByteRange; trailingComma: boolean
  presentation: TablePresentation[]; trivia: ByteRange[]
}
/** Header cells are the first columns entries; the header owns only its wrapper. */
export type LiteralTable = TableDetails & { kind: 'literal'; cells: TableCell[]; header?: TableHeader }
export type SyncedTable = TableDetails & { kind: 'synced'; bindingId: string; header: boolean; dataRange: ByteRange }
export type TableProjection = LiteralTable | SyncedTable
export type TableNode = EditableNode & { role: 'table'; table: TableProjection }
export type TableSelection = { revision: LocalRevision; node: TableNode; row: number; column: number }
/** Literal media argument values; raw spelling remains in valueRange. */
export type MediaValue = { kind: 'string'; value: string } | { kind: 'ratio'; percent: number }
  | { kind: 'length'; value: number; unit: 'pt' | 'mm' | 'cm' | 'in' | 'em' } | { kind: 'auto' | 'none' }
  | { kind: 'align'; value: 'left' | 'center' | 'right' } | { kind: 'content'; text: string } | { kind: 'bool'; value: boolean }
export type MediaArgument = {
  name: 'alt' | 'caption' | 'width' | 'height' | 'fit' | 'scaling' | 'align' | 'decorative'
  /** `name: value`; removeRange adds the comma and whitespace before it. */
  range: ByteRange; valueRange: ByteRange; removeRange: ByteRange; value: MediaValue
}
export type MediaDetails = {
  call: 'media' | 'youtube'; kind: 'image' | 'video' | 'youtube'
  /** The first argument, a string literal; valueRange includes its quotes. */
  source: { value: string; valueRange: ByteRange }
  arguments: MediaArgument[]
  /** End of the last argument, where a new argument goes. */
  appendAt: number
}
export type MediaNode = EditableNode & { role: 'media'; media: MediaDetails }
/** The first top-level `sakka.typ` import with an item list or `*`; names lists unrenamed items. */
export type SakkaImport = { range: ByteRange; itemsEnd: number; names: string[]; wildcard: boolean }
export type ImportProvenance = { label: string; importedAt: string; sourceId?: string }
export type TableCommand = { kind: 'row' | 'column'; action: 'insert' | 'remove'; index: number }
  | { kind: 'header'; enabled: boolean } | { kind: 'style'; preset: 'simple' | 'grid' | 'striped' } | { kind: 'delete' }
export type ProjectionNode = EditableNode | { kind: 'opaque'; range: ByteRange; reason: string }
/** Revision-bound run identity plus checked, run-local UTF-16 selection. */
export type MappedSelection = { runRange: ByteRange; anchor: number; head: number; affinity: 'before' | 'after' }
type VisualTarget = { nodeRange: ByteRange; selection: MappedSelection; historyGroup?: string }
export type VisualIntent = VisualTarget & (
  | { kind: 'replace'; text: string }
  | { kind: 'paragraph' | 'break' }
  | { kind: 'heading'; level: 0 | 1 | 2 | 3 }
  | { kind: 'inlineMark'; mark: 'strong' | 'emphasis' | 'code'; action: 'add' | 'remove' }
  | { kind: 'link'; href: string }
  | { kind: 'tableRow' | 'tableColumn'; action: 'insert' | 'remove'; index: number }
  | { kind: 'tableStyle'; style: Record<string, string> }
)
export type NeedsParse = { kind: 'needsParse'; revision: LocalRevision }
export type SourceDiagnostic = { range: ByteRange; message: string }
export type Projection = {
  revision: LocalRevision
  mode: 'visual' | 'source'
  byteLength: number
  nodes: ProjectionNode[]
  diagnostics: SourceDiagnostic[]
  /** CST proof that supported calls are unshadowed at the append position. */
  canAppendTable?: boolean
  /** Last safe top-level boundary before a CST-proved builtin shadow; literal paragraph proof is also required. */
  tableInsertionEnd?: number
  sakkaImport?: SakkaImport
  /** Last top-level boundary before `media` or `youtube` is bound to anything but `sakka.typ`; absent when nothing rebinds them. */
  mediaInsertionEnd?: number
}
export type ParseRequest =
  | { kind: 'open'; revision: LocalRevision; body: string }
  | { kind: 'edit'; baseRevision: LocalRevision; revision: LocalRevision; edits: RawEdit[] }
export type SyntaxFailureCode = 'limit' | 'invalid_request' | 'invalid_boundary'
  | 'invalid_edits' | 'source_mismatch' | 'stale_revision' | 'invalid_revision' | 'unavailable'
export type SyntaxWorkerMessage = { id: number; request: ParseRequest }
/** Sent only to a syntax worker started to build a post file; `draftJson` is a `DocumentDraft` as JSON. */
export type DocumentFileMessage = { id: number; request: { kind: 'documentFile'; draftJson: string } }
/** The post file, or why it could not be built. */
export type DocumentFileReply = { id: number; file: string } | { id: number; error: string }
export type SyntaxWorkerReply = {
  id: number
  fatal?: boolean
  projection?: Projection
  error?: { code: SyntaxFailureCode }
  metrics?: { elapsedMs: number; wasmBytes: number; parsedBytes?: number }
}
/** The worker name Download starts the syntax worker under; such an instance builds post files and never parses. */
export const POST_FILE_WORKER = 'post-file'
