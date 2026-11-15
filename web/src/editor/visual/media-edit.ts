// Plans image argument changes and media block removal as source edits on the parser's ranges.
import { typstString } from '../typst-string'
import { readMediaArguments } from './media-attributes'
import { encodeLiteral } from './projection'
import { createCoordinates } from './source-coordinates'
import { MAX_BODY_BYTES } from './source-session'
import type { DocumentTransaction, EditRejected, SourceSnapshot } from './document-types'
import type { ByteRange, MediaNode, Projection, RawEdit } from './types'

type Align = 'left' | 'center' | 'right'
type Fit = 'contain' | 'cover' | 'stretch'
type Scaling = 'smooth' | 'pixelated'
export type MediaChange = { name: 'align'; value: Align } | { name: 'fit'; value: Fit } | { name: 'width'; percent: number }
  | { name: 'scaling'; value: Scaling } | { name: 'alt'; text: string } | { name: 'caption'; text: string } | { name: 'source'; value: string }
export type MediaControlState = { name: string; align: Align; fit: Fit; widthPercent?: number; scaling: Scaling; alt: string; caption: string }

const encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', { fatal: true })
const size = (text: string) => encoder.encode(text).length
const aligns: readonly string[] = ['left', 'center', 'right'], fits: readonly string[] = ['contain', 'cover', 'stretch'], scalings: readonly string[] = ['smooth', 'pixelated']
// Every line break Typst's lexer knows; a caption is one line of content.
const lineBreak = /[\n\r\u000b\u000c\u0085\u2028\u2029]/
const whitespace = (byte: number | undefined) => byte === 32 || byte === 9 || byte === 10 || byte === 13
const reject = (snapshot: SourceSnapshot, code: EditRejected['code'] = 'unsupported_edit'): EditRejected => ({ kind: 'rejected', code, revision: snapshot.revision })

/** The image controls' values, read as `sakka.typ` reads the arguments. */
export function mediaControls(node: MediaNode): MediaControlState {
  const shown = readMediaArguments(node.media)
  const value = (name: string) => node.media.arguments.find(argument => argument.name === name)?.value
  const fit = value('fit'), scaling = value('scaling')
  return { name: node.media.source.value, align: shown.align,
    fit: fit?.kind === 'string' && fits.includes(fit.value) ? fit.value as Fit : 'cover',
    ...(shown.widthPercent === null ? {} : { widthPercent: Math.round(shown.widthPercent) }),
    scaling: scaling?.kind === 'string' && scaling.value === 'pixelated' ? 'pixelated' : 'smooth',
    alt: shown.alt, caption: shown.caption ?? '' }
}

/** Rewrites one argument of an image call (or its source) and leaves every other byte of the call as written. */
export function planMediaChange(projection: Projection, block: number, change: MediaChange, snapshot: SourceSnapshot): DocumentTransaction | EditRejected {
  const node = mediaNode(projection, block)
  if (!node || node.media.call !== 'media' || node.media.kind !== 'image') return reject(snapshot)
  const checked = verified(projection, node, snapshot)
  if ('kind' in checked) return checked
  let edits: RawEdit[]
  if (change.name === 'source') {
    if (typeof change.value !== 'string' || !change.value) return reject(snapshot)
    edits = [checked.edit(node.media.source.valueRange, typstString(change.value))]
  } else {
    const spelling = spell(change)
    if (spelling === null) return reject(snapshot)
    const present = node.media.arguments.find(argument => argument.name === change.name)
    if (spelling === undefined) edits = present ? [checked.edit(present.removeRange, '')] : []
    else if (present) edits = [checked.edit(present.valueRange, spelling)]
    else edits = [checked.edit({ from: node.media.appendAt, to: node.media.appendAt }, `, ${change.name}: ${spelling}`)]
  }
  edits = edits.filter(edit => edit.insert !== edit.expected)
  const delta = edits.reduce((sum, edit) => sum + size(edit.insert) - edit.range.to + edit.range.from, 0)
  if (checked.length + delta > MAX_BODY_BYTES) return reject(snapshot, 'limit')
  return { baseRevision: snapshot.revision, origin: 'toolbar', edits,
    selection: { anchor: node.range.from, head: node.range.to, affinity: 'after' },
    selectionAfter: { anchor: node.range.from, head: node.range.to + delta, affinity: 'after' },
    historyGroup: `media:change:${snapshot.revision}` }
}

/**
 * Deletes a media block with the whitespace beside it. At the body start the run after goes, at
 * the body end the run before. Between two blocks, both runs and the block become one paragraph
 * break of as many line breaks as the longer run held, at least two, so the blocks around it
 * stay apart; the indentation of the next line goes with the run, so that line cannot continue
 * a list item above. A comment or any other text next to the block stays.
 */
export function planMediaRemove(projection: Projection, block: number, snapshot: SourceSnapshot): DocumentTransaction | EditRejected {
  const node = mediaNode(projection, block)
  if (!node) return reject(snapshot)
  const checked = verified(projection, node, snapshot)
  if ('kind' in checked) return checked
  const body = checked.body
  let before = node.range.from, after = node.range.to
  while (before > 0 && whitespace(body[before - 1])) before--
  while (after < body.length && whitespace(body[after])) after++
  let edit: RawEdit, caret: number
  if (before === 0) { edit = checked.edit({ from: node.range.from, to: after }, ''); caret = node.range.from }
  else if (after === body.length) { edit = checked.edit({ from: before, to: node.range.to }, ''); caret = before }
  else {
    const eol = createCoordinates(snapshot.document.body).paragraphSeparator(before)
    if (typeof eol !== 'string') return reject(snapshot, 'invalid_boundary')
    const separator = eol.repeat(Math.max(2, lineBreaks(body, before, node.range.from), lineBreaks(body, node.range.to, after)))
    edit = checked.edit({ from: before, to: after }, separator); caret = before + size(separator)
  }
  return { baseRevision: snapshot.revision, origin: 'toolbar', edits: [edit],
    selection: { anchor: node.range.from, head: node.range.to, affinity: 'after' },
    selectionAfter: { anchor: caret, head: caret, affinity: 'after' },
    historyGroup: `media:remove:${snapshot.revision}` }
}

/** Line breaks in `body[from, to)`, a CR LF counted once. */
function lineBreaks(body: Uint8Array, from: number, to: number): number {
  let count = 0
  for (let at = from; at < to; at++) if (body[at] === 10 || body[at] === 13 && body[at + 1] !== 10) count++
  return count
}

function mediaNode(projection: Projection, block: number): MediaNode | undefined {
  const node = Number.isInteger(block) ? projection.nodes[block] : undefined
  return node?.kind === 'editable' && node.role === 'media' && node.media ? node as MediaNode : undefined
}

/** The new spelling of an argument; undefined removes it, null refuses the value. */
function spell(change: Exclude<MediaChange, { name: 'source' }>): string | undefined | null {
  switch (change.name) {
    case 'align': return aligns.includes(change.value) ? typstString(change.value) : null
    case 'fit': return fits.includes(change.value) ? typstString(change.value) : null
    case 'scaling': return scalings.includes(change.value) ? typstString(change.value) : null
    case 'width': return Number.isInteger(change.percent) && change.percent >= 1 && change.percent <= 100 ? `${change.percent}%` : null
    case 'alt': return typeof change.text !== 'string' ? null : change.text ? typstString(change.text) : undefined
    case 'caption': {
      if (typeof change.text !== 'string') return null
      if (!change.text) return undefined
      if (lineBreak.test(change.text)) return null
      const encoded = encodeLiteral(change.text, { before: '', after: '', lineStart: true }, false)
      return encoded ? `[${encoded.raw}]` : null
    }
  }
}

/**
 * The snapshot body, checked against the node: same revision, no local structural change, and
 * the source string and each argument name still at the node's offsets. Edits made through it
 * expect the body's text at their range.
 */
function verified(projection: Projection, node: MediaNode, snapshot: SourceSnapshot) {
  const stale = reject(snapshot, 'stale_revision')
  if (projection.revision !== snapshot.revision || node.structuralRevision !== undefined) return stale
  const body = encoder.encode(snapshot.document.body)
  // Checked for empty ranges too, such as the append point, where decoding cannot fail.
  const boundary = (at: number) => at === body.length || (body[at]! & 0xc0) !== 0x80
  const text = (range: ByteRange): string | undefined => {
    if (!Number.isSafeInteger(range.from) || !Number.isSafeInteger(range.to) || range.from < 0 || range.to < range.from || range.to > body.length
      || !boundary(range.from) || !boundary(range.to)) return undefined
    try { return decoder.decode(body.subarray(range.from, range.to)) } catch { return undefined }
  }
  const media = node.media, quoted = text(media.source.valueRange)
  if (text(node.range) === undefined || quoted === undefined || quoted.length < 2 || !quoted.startsWith('"') || !quoted.endsWith('"')
    || text({ from: media.appendAt, to: media.appendAt }) === undefined
    || media.arguments.some(argument => !text(argument.range)?.startsWith(argument.name) || text(argument.valueRange) === undefined || text(argument.removeRange) === undefined)) return stale
  return { body, length: body.length, edit: (range: ByteRange, insert: string): RawEdit => ({ range: { ...range }, expected: text(range)!, insert }) }
}
