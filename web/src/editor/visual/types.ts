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
/** Absent details encode one identity-mapped paragraph and default capabilities. */
export type EditableNode = {
  kind: 'editable'; range: ByteRange; text: string
  role?: 'heading' | 'listItem' | 'quote' | 'rule'
  contentRange?: ByteRange; prefixRange?: ByteRange; level?: number; ordered?: boolean; number?: number
  children?: InlineNode[]; trivia?: ByteRange[]; capabilities?: ProjectionCapability[]
  /** Set only by local advancement; structural commands await a fresh CST. */
  structuralRevision?: LocalRevision
}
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
}
export type ParseRequest =
  | { kind: 'open'; revision: LocalRevision; body: string }
  | { kind: 'edit'; baseRevision: LocalRevision; revision: LocalRevision; edits: RawEdit[] }
export type SyntaxFailureCode = 'limit' | 'invalid_request' | 'invalid_boundary'
  | 'invalid_edits' | 'source_mismatch' | 'stale_revision' | 'invalid_revision' | 'unavailable'
export type SyntaxWorkerMessage = { id: number; request: ParseRequest }
export type SyntaxWorkerReply = {
  id: number
  fatal?: boolean
  projection?: Projection
  error?: { code: SyntaxFailureCode }
  metrics?: { elapsedMs: number; wasmBytes: number; parsedBytes?: number }
}
