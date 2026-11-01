import { SyntaxClient, type SyntaxTransport } from '../../src/editor/visual/syntax-client'
import { createSourceSession } from '../../src/editor/visual/source-session'
import { advanceLiteralProjection, inlineNodes, planVisualEdit } from '../../src/editor/visual/projection'
import { createCoordinates } from '../../src/editor/visual/source-coordinates'
import type { AppliedTransaction, DocumentDraft, DocumentTransaction, RawSelection } from '../../src/editor/visual/document-types'
import type { EditableNode, LiteralRun, Projection, SyntaxWorkerMessage, SyntaxWorkerReply } from '../../src/editor/visual/types'

class DelayedTransport extends EventTarget implements SyntaxTransport {
  delay = false
  holdFatal = false
  terminal: SyntaxWorkerReply[] = []
  terminated = false
  readonly worker = new Worker(new URL('../../src/editor/visual/syntax-worker.ts', import.meta.url), { type: 'module' })
  readonly metrics: { revision?: number; elapsedMs: number; wasmBytes: number; parsedBytes?: number }[] = []
  constructor() {
    super()
    this.worker.addEventListener('message', (event: MessageEvent<SyntaxWorkerReply>) => {
      const data = event.data
      if (data.metrics) this.metrics.push({ revision: data.projection?.revision, ...data.metrics })
      if (data.fatal && this.holdFatal) { this.terminal.push(data); return }
      const deliver = () => this.dispatchEvent(new MessageEvent('message', { data }))
      // Only delivery is delayed; the parser and protocol are the production worker.
      const wait = this.delay ? (data.projection?.revision === 2 ? 700 : 200) : 0
      setTimeout(deliver, wait)
    })
    this.worker.addEventListener('error', () => this.dispatchEvent(new Event('error')))
    this.worker.addEventListener('messageerror', () => this.dispatchEvent(new Event('messageerror')))
  }
  postMessage(message: SyntaxWorkerMessage): void { this.worker.postMessage(message) }
  terminate(): void { this.terminated = true; this.worker.terminate() }
}
const transport = new DelayedTransport()
const client = new SyntaxClient(transport)
const input = document.querySelector<HTMLTextAreaElement>('#source')!
function draft(body: string): DocumentDraft {
  return { frontmatter: { raw: '[post]\r\nunknown = "preserve"', bodySeparator: '\r\n\r\n' }, body,
    metadata: { title: 'Title', tags: ['tag'], summary: '', byline: '', draft: true, date: '', publishAt: null,
      visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null }, tableSources: [] }
}
let session = createSourceSession(draft(''))
// Selection is evidence derived from the owner's successful transactions.
let selection: RawSelection = { anchor: 0, head: 0, affinity: 'after' }
let latest: Projection | undefined
const failures: string[] = []
const frames: number[] = []
let localVisual: Projection | undefined
let visualCursor = 0
let sourceOnly = false
const budgetOutcomes: string[] = []
function failed(error: { code: string }): void {
  if (error.code !== 'stale_revision') { sourceOnly = true; failures.push(error.code) }
}
function checked(value: number | { code: string }): number {
  if (typeof value !== 'number') throw value
  return value
}
function transact(tx: DocumentTransaction): AppliedTransaction {
  const change = session.transact(tx)
  if (change.kind === 'rejected') throw change
  selection = { ...change.selectionAfter }
  return change
}
function load(text: string, render: boolean): void {
  const next = createSourceSession(draft(text))
  session = next
  selection = { anchor: 0, head: 0, affinity: 'after' }
  if (render) input.value = text
}
function localAppend(text: string, render: boolean): AppliedTransaction {
  const snapshot = session.snapshot()
  const offset = new TextEncoder().encode(snapshot.document.body).length
  const change = transact({ baseRevision: snapshot.revision, origin: 'source', historyGroup: 'fixture-typing',
    selection: { anchor: offset, head: offset, affinity: 'after' },
    edits: [{ range: { from: offset, to: offset }, expected: '', insert: text }] })
  if (render) {
    input.value = change.document.body
    const cursor = checked(createCoordinates(change.document.body).rawByteToView(change.selectionAfter.head))
    input.setSelectionRange(cursor, cursor)
  }
  return change
}
function parseChange(change: AppliedTransaction): Promise<Projection> {
  return client.apply(change.beforeRevision, change.revision, change.edits)
    .then(value => { latest = value; return value })
}
const initial = session.snapshot()
const ready = client.open(initial.revision, initial.document.body).then(value => { latest = value })

input.addEventListener('input', () => {
  const started = performance.now()
  const snapshot = session.snapshot()
  const body = snapshot.document.body
  try {
    const coordinates = createCoordinates(body)
    const next = input.value
    const oldView = body.replace(/\r\n|\r/g, '\n')
    const before = Array.from(oldView), after = Array.from(next)
    let prefix = 0
    while (prefix < before.length && prefix < after.length && before[prefix] === after[prefix]) prefix++
    let suffix = 0
    while (suffix < before.length - prefix && suffix < after.length - prefix
      && before[before.length - suffix - 1] === after[after.length - suffix - 1]) suffix++
    const startView = before.slice(0, prefix).join('').length
    const endView = before.slice(0, before.length - suffix).join('').length
    const from = checked(coordinates.viewToRawByte(startView)), to = checked(coordinates.viewToRawByte(endView))
    const start16 = checked(coordinates.rawByteToUtf16(from)), end16 = checked(coordinates.rawByteToUtf16(to))
    const insert = after.slice(prefix, after.length - suffix).join('')
    const resultCoordinates = createCoordinates(body.slice(0, start16) + insert + body.slice(end16))
    const change = transact({ baseRevision: snapshot.revision, origin: 'source', historyGroup: 'fixture-input',
      edits: [{ range: { from, to }, expected: body.slice(start16, end16), insert }],
      selection: { anchor: from, head: to, affinity: 'after' },
      selectionAfter: { anchor: checked(resultCoordinates.viewToRawByte(input.selectionStart)),
        head: checked(resultCoordinates.viewToRawByte(input.selectionEnd)), affinity: 'after' } })
    // The source owner advances before any asynchronous parse result.
    if (change.revision !== change.beforeRevision) void parseChange(change).catch(failed)
  } catch (error) {
    failed(error as { code: string })
    input.value = body
    const coordinates = createCoordinates(body)
    input.setSelectionRange(checked(coordinates.rawByteToView(selection.anchor)), checked(coordinates.rawByteToView(selection.head)))
  }
  requestAnimationFrame(() => frames.push(performance.now() - started))
})

function visualTarget(projection: Projection) {
  const node = projection.nodes.findLast(value => value.kind === 'editable') as EditableNode | undefined
  if (!node) throw new Error('No proved literal block')
  const run = inlineNodes(node).findLast(value => value.kind === 'text') as LiteralRun | undefined
  if (!run) throw new Error('No proved literal run')
  return { nodeRange: node.range, selection: { runRange: run.range,
    anchor: run.text.length, head: run.text.length, affinity: 'after' as const } }
}
const proof = {
  ready,
  delay(value: boolean) { transport.delay = value },
  snapshot() {
    const snapshot = session.snapshot()
    return { body: snapshot.document.body, revision: snapshot.revision, sessionRevision: snapshot.revision,
      metadata: snapshot.document.metadata, frontmatter: snapshot.document.frontmatter, selection: { ...selection },
      latest, visual: localVisual, visualCursor, failures: [...failures], frames: [...frames], cursor: input.selectionStart, metrics: [...transport.metrics],
      sourceOnly, heldFatal: transport.terminal.length, terminated: transport.terminated, budgetOutcomes: [...budgetOutcomes] }
  },
  async open(text: string, render = true) {
    try {
      load(text, render)
      const snapshot = session.snapshot()
      latest = await client.open(snapshot.revision, snapshot.document.body)
      return latest
    } catch (error) { failed(error as { code: string }); throw error }
  },
  async append(text: string, render = true) {
    try { return await parseChange(localAppend(text, render)) }
    catch (error) { failed(error as { code: string }); throw error }
  },
  visualBurst(texts: string[]) {
    localVisual = latest
    if (!localVisual || localVisual.revision !== session.snapshot().revision) throw new Error('Visual parse is not current')
    for (const text of texts) {
      const intent = { ...visualTarget(localVisual), kind: 'replace' as const, text, historyGroup: 'visual-proof' }
      const planned = planVisualEdit(localVisual, intent, session.snapshot())
      if ('kind' in planned) throw new Error(`Visual plan failed: ${planned.code}`)
      const change = transact(planned)
      const advanced = advanceLiteralProjection(localVisual, change)
      if ('kind' in advanced) throw new Error('Literal typing unexpectedly waited for a parse')
      localVisual = advanced
      visualCursor = (localVisual.nodes.findLast(value => value.kind === 'editable') as EditableNode).text.length
      document.querySelector('#visual')!.textContent = localVisual.nodes.map(node => node.kind === 'editable' ? node.text : '').join('')
      void parseChange(change).then(value => { localVisual = value }).catch(failed)
    }
    const before = session.snapshot()
    const cancelled = planVisualEdit(localVisual, { ...visualTarget(localVisual), kind: 'heading', level: 2 }, before)
    if (!('kind' in cancelled)) throw new Error('A stale structural command was accepted')
    return { cancelled, before, after: session.snapshot() }
  },
  async verifyRaw() {
    const snapshot = session.snapshot(), body = snapshot.document.body
    const edits = [{ range: { from: 0, to: new TextEncoder().encode(body).length }, expected: body, insert: body }]
    const noop = transact({ baseRevision: snapshot.revision, origin: 'source', edits, selection, historyGroup: 'verify-raw' })
    if (noop.revision !== snapshot.revision) throw new Error('A no-op changed the source revision')
    try {
      // The real worker must match the complete exact raw body, including separators.
      await client.apply(snapshot.revision, snapshot.revision + 1, edits)
    } catch (error) { failed(error as { code: string }); throw error }
    finally {
      // Probe-only parser revisions never enter document history or caller revisions.
      latest = await client.open(snapshot.revision, body)
    }
    return latest
  },
  beginMemory(text: string) {
    transport.holdFatal = true
    load(text, false)
    const snapshot = session.snapshot()
    void client.open(snapshot.revision, snapshot.document.body)
      .then(value => { latest = value; budgetOutcomes.push('visual') })
      .catch(error => { failed(error); budgetOutcomes.push(error.code) })
  },
  beginBudget(text: string) {
    transport.holdFatal = true
    load(text, true)
    const snapshot = session.snapshot()
    const end = new TextEncoder().encode(snapshot.document.body).length
    // Set the native cursor through a no-op owned selection transaction.
    transact({ baseRevision: snapshot.revision, origin: 'source', edits: [],
      selection: { anchor: end, head: end, affinity: 'after' }, historyGroup: 'budget-load' })
    input.setSelectionRange(input.value.length, input.value.length)
    void client.open(snapshot.revision, snapshot.document.body).then(() => budgetOutcomes.push('unexpected-visual'))
      .catch(error => { failed(error); budgetOutcomes.push(error.code) })
    for (const tail of ['\n// retained later edit', ' 9']) {
      const change = localAppend(tail, true)
      void parseChange(change).then(() => budgetOutcomes.push('unexpected-visual'))
        .catch(error => { failed(error); budgetOutcomes.push(error.code) })
    }
  },
  releaseBudget() {
    transport.holdFatal = false
    for (const data of transport.terminal.splice(0)) transport.dispatchEvent(new MessageEvent('message', { data }))
  },
  async benchmark(bytes: number, samples = 30) {
    transport.delay = false
    const paragraph = 'Hello Typst with words, emoji 😀 and retained source.\n\n'
    const encoded = new TextEncoder().encode(paragraph)
    const text = paragraph.repeat(Math.floor(bytes / encoded.length))
    const offset = new TextEncoder().encode(text).length
    const initial: number[] = [], incremental: number[] = []
    const firstMetric = transport.metrics.length
    try {
      // Parser timing excludes native input, source history and full-session setup.
      for (let i = 0; i < samples + 3; i++) {
        let start = performance.now()
        await client.open(1, text)
        if (i >= 3) initial.push(performance.now() - start)
        start = performance.now()
        await client.apply(1, 2, [{ range: { from: offset, to: offset }, expected: '', insert: 'x' }])
        if (i >= 3) incremental.push(performance.now() - start)
      }
      // Capture before restoration; each measured pair remains revisions 1 and 2.
      return { actualBytes: offset, samples, initial, incremental, metrics: transport.metrics.slice(firstMetric + 6) }
    } catch (error) { failed(error as { code: string }); throw error }
    finally {
      const snapshot = session.snapshot()
      latest = await client.open(snapshot.revision, snapshot.document.body)
    }
  },
  destroy() { client.destroy() },
}
Object.assign(window, { syntaxProof: proof })
