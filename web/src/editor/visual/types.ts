/** Exact raw UTF-8 offsets; never CodeMirror's normalized UTF-16 offsets. */
export type ByteRange = { from: number; to: number }
export type RawEdit = { range: ByteRange; expected: string; insert: string }
export type LocalRevision = number
export type ProjectionNode =
  | { kind: 'editable'; range: ByteRange; text: string }
  | { kind: 'opaque'; range: ByteRange; reason: string }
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
