import type { ParseRequest, Projection, RawEdit, SyntaxFailureCode, SyntaxWorkerMessage, SyntaxWorkerReply } from './types'

export interface SyntaxTransport extends EventTarget {
  postMessage(message: SyntaxWorkerMessage): void
  terminate(): void
}
export class SyntaxClientError extends Error {
  constructor(readonly code: SyntaxFailureCode) { super(`Typst parser: ${code}`) }
}
type Pending = {
  revision: number; generation: number; bytes: number; timer: ReturnType<typeof setTimeout>
  resolve(value: Projection): void; reject(error: SyntaxClientError): void
}
const codes = new Set<SyntaxFailureCode>(['limit', 'invalid_request', 'invalid_boundary', 'invalid_edits',
  'source_mismatch', 'stale_revision', 'invalid_revision', 'unavailable'])

/** Source remains with the caller; only current, matching parser replies escape. */
export class SyntaxClient {
  private latestRevision: number | undefined
  private sequence = 0
  private pending = new Map<number, Pending>()
  private pendingBytes = 0
  private closed = false
  private generation = 0
  private needsOpen = true

  constructor(private readonly transport: SyntaxTransport) {
    transport.addEventListener('message', this.receive)
    transport.addEventListener('error', this.failed)
    transport.addEventListener('messageerror', this.failed)
  }

  open(revision: number, body: string): Promise<Projection> {
    return this.send({ kind: 'open', revision, body })
  }
  apply(baseRevision: number, revision: number, edits: RawEdit[]): Promise<Projection> {
    return this.send({ kind: 'edit', baseRevision, revision, edits })
  }
  destroy(): void {
    this.retire()
  }

  private send(request: ParseRequest): Promise<Projection> {
    if (this.closed) return Promise.reject(new SyntaxClientError('unavailable'))
    let bytes: number
    try {
      if (!validRevision(request.revision)) throw new SyntaxClientError('invalid_revision')
      if (request.kind === 'edit') {
        if (this.needsOpen || request.baseRevision !== this.latestRevision) throw new SyntaxClientError('stale_revision')
        if (!validRevision(request.baseRevision) || request.revision <= request.baseRevision) throw new SyntaxClientError('invalid_revision')
        bytes = 256
        for (const edit of request.edits) {
          if (!Number.isSafeInteger(edit.range.from) || !Number.isSafeInteger(edit.range.to)
            || edit.range.from < 0 || edit.range.to < edit.range.from) throw new SyntaxClientError('invalid_boundary')
          bytes += textBytes(edit.expected) + textBytes(edit.insert) + 128
        }
      } else {
        bytes = textBytes(request.body) + 256
        if (bytes - 256 > 4 * 1024 * 1024) throw new SyntaxClientError('limit')
      }
      if (this.pending.size >= 64 || this.pendingBytes + bytes > 8 * 1024 * 1024) throw new SyntaxClientError('limit')
    } catch (error) {
      return Promise.reject(error instanceof SyntaxClientError ? error : new SyntaxClientError('invalid_request'))
    }
    if (request.kind === 'open') {
      this.generation++
      this.needsOpen = false
    }
    this.latestRevision = request.revision
    const id = ++this.sequence
    return new Promise((resolve, reject) => {
      const timer = setTimeout(this.retire, 10_000)
      this.pending.set(id, { revision: request.revision, generation: this.generation, bytes, timer, resolve, reject })
      this.pendingBytes += bytes
      try { this.transport.postMessage({ id, request }) }
      catch { this.retire() }
    })
  }

  private receive = (event: Event): void => {
    const message: unknown = (event as MessageEvent).data
    if (this.closed || !record(message)) return
    if (message.fatal === true || (record(message.error) && message.error.code === 'unavailable')) {
      this.retire()
      return
    }
    if (!Number.isSafeInteger(message.id)) return
    const pending = this.release(message.id as number)
    if (!pending) return
    if (record(message.error) && codes.has(message.error.code as SyntaxFailureCode)) {
      const code = message.error.code as SyntaxFailureCode
      if (pending.generation === this.generation) {
        this.needsOpen = true
        for (const [id, request] of this.pending) {
          if (request.generation === pending.generation) this.release(id)?.reject(new SyntaxClientError(code))
        }
      }
      pending.reject(new SyntaxClientError(code))
    } else if (!isProjection(message.projection) || message.projection.revision !== pending.revision) {
      pending.reject(new SyntaxClientError('invalid_request'))
      this.retire()
    } else if (pending.generation !== this.generation || pending.revision !== this.latestRevision) {
      pending.reject(new SyntaxClientError('stale_revision'))
    } else { pending.resolve(message.projection) }
  }

  private failed = (): void => { this.retire() }
  private retire = (): void => {
    if (this.closed) return
    this.closed = true
    for (const id of this.pending.keys()) this.release(id)?.reject(new SyntaxClientError('unavailable'))
    this.transport.removeEventListener('message', this.receive)
    this.transport.removeEventListener('error', this.failed)
    this.transport.removeEventListener('messageerror', this.failed)
    this.transport.terminate()
  }
  private release(id: number): Pending | undefined {
    const pending = this.pending.get(id)
    if (pending) {
      this.pending.delete(id)
      this.pendingBytes -= pending.bytes
      clearTimeout(pending.timer)
    }
    return pending
  }
}

function validRevision(value: number): boolean { return Number.isSafeInteger(value) && value >= 0 }
function textBytes(text: string): number {
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i)
    if (code >= 0xd800 && code <= 0xdbff) {
      const next = text.charCodeAt(++i)
      if (!(next >= 0xdc00 && next <= 0xdfff)) throw new SyntaxClientError('invalid_boundary')
    } else if (code >= 0xdc00 && code <= 0xdfff) throw new SyntaxClientError('invalid_boundary')
  }
  return new TextEncoder().encode(text).byteLength
}
function record(value: unknown): value is Record<string, unknown> { return typeof value === 'object' && value !== null }
function isProjection(value: unknown): value is Projection {
  if (!record(value) || !validRevision(value.revision as number) || !Number.isSafeInteger(value.byteLength)
    || (value.byteLength as number) < 0 || (value.byteLength as number) > 4 * 1024 * 1024
    || !['visual', 'source'].includes(value.mode as string) || !Array.isArray(value.nodes) || !Array.isArray(value.diagnostics)) return false
  const range = (valueRange: unknown): boolean => record(valueRange)
    && Number.isSafeInteger(valueRange.from) && Number.isSafeInteger(valueRange.to)
    && (valueRange.from as number) >= 0 && (valueRange.to as number) >= (valueRange.from as number)
    && (valueRange.to as number) <= (value.byteLength as number)
  return value.nodes.every(node => record(node) && range(node.range)
    && ((node.kind === 'editable' && typeof node.text === 'string') || (node.kind === 'opaque' && typeof node.reason === 'string')))
    && value.diagnostics.every(item => record(item) && range(item.range) && typeof item.message === 'string')
    && (value.mode !== 'source' || value.nodes.length === 0)
}

export type { SyntaxWorkerReply }
