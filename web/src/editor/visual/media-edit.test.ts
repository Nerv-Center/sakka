import { describe, expect, it } from 'vitest'
import { mediaControls, planMediaChange, planMediaRemove, type MediaChange } from './media-edit'
import { moveMedia } from './projection-offsets'
import { createSourceSession } from './source-session'
import { projectionFixture } from './test-projections'
import type { AppliedTransaction, DocumentDraft, DocumentTransaction, EditRejected, SourceSession } from './document-types'
import type { EditableNode, MediaNode, Projection } from './types'

const IMPORT = '#import "sakka.typ": media\n\n'
const bytes = (value: string) => new TextEncoder().encode(value).length
function session(body: string): SourceSession {
  const document: DocumentDraft = { body, frontmatter: { raw: '# keep', bodySeparator: '\n\n' }, tableSources: [],
    metadata: { title: 'Title', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
      visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null } }
  return createSourceSession(document)
}
const captionOf = (projection: Projection) => (projection.nodes.find(node => node.kind === 'editable' && node.role === 'media') as MediaNode | undefined)?.media.arguments.find(argument => argument.name === 'caption')?.value
/** Editable blocks that hold text, as `[role, text]` with the text trimmed. */
const blocksOf = (projection: Projection) => projection.nodes.filter((node): node is EditableNode => node.kind === 'editable' && node.text.trim() !== '').map(node => [node.role ?? 'paragraph', node.text.trim()])
const blockOf = (projection: Projection) => projection.nodes.findIndex(node => node.kind === 'editable' && node.role === 'media')
function fixture(name: string) {
  const { body, projection } = projectionFixture(name), owner = session(body), block = blockOf(projection)
  return { body, projection, owner, block, node: projection.nodes[block] as MediaNode }
}
/** Plans the change on the named fixture and applies it; returns the plan and the resulting body. */
function change(name: string, value: MediaChange) {
  const { projection, owner, block, node } = fixture(name)
  const planned = planMediaChange(projection, block, value, owner.snapshot())
  if ('kind' in planned) throw new Error(`rejected: ${planned.code}`)
  const applied = owner.transact(planned)
  expect(applied.kind).toBe('applied')
  return { planned, node, body: (applied as AppliedTransaction).document.body }
}
function remove(name: string) {
  const { projection, owner, block } = fixture(name)
  const planned = planMediaRemove(projection, block, owner.snapshot())
  if ('kind' in planned) throw new Error(`rejected: ${planned.code}`)
  const applied = owner.transact(planned)
  expect(applied.kind).toBe('applied')
  return { planned, body: (applied as AppliedTransaction).document.body }
}
const rejected = (value: DocumentTransaction | EditRejected) => 'kind' in value ? value.code : 'planned'

describe('planMediaChange', () => {
  it('changes only the align value', () => {
    const { planned, node, body } = change('media-edit-align', { name: 'align', value: 'right' })
    expect(body).toBe(IMPORT + '#media("a.jpg", align: "right", alt: "x")')
    const align = node.media.arguments.find(argument => argument.name === 'align')!
    expect(planned.edits).toEqual([{ range: align.valueRange, expected: 'left', insert: '"right"' }])
  })
  it('appends a missing argument', () => {
    expect(change('media-edit-bare', { name: 'width', percent: 50 }).body).toBe(IMPORT + '#media("a.jpg", width: 50%)')
    expect(change('media-edit-trailing-comma', { name: 'width', percent: 50 }).body).toBe(IMPORT + '#media("a.jpg", width: 50%,)')
  })
  it('replaces a present width and writes fit and scaling as strings', () => {
    expect(change('media-edit-alt-width', { name: 'width', percent: 100 }).body).toBe(IMPORT + '#media("a.jpg", alt: "x", width: 100%)')
    expect(change('media-edit-bare', { name: 'fit', value: 'contain' }).body).toBe(IMPORT + '#media("a.jpg", fit: "contain")')
    expect(change('media-edit-bare', { name: 'scaling', value: 'pixelated' }).body).toBe(IMPORT + '#media("a.jpg", scaling: "pixelated")')
  })
  it('refuses a width that is not a whole percent from 1 to 100', () => {
    const { projection, owner, block } = fixture('media-edit-bare')
    for (const percent of [0, 101, 50.5, Number.NaN]) expect(rejected(planMediaChange(projection, block, { name: 'width', percent }, owner.snapshot()))).toBe('unsupported_edit')
  })
  it('removes an emptied alt text with its comma', () => {
    expect(change('media-edit-alt-width', { name: 'alt', text: '' }).body).toBe(IMPORT + '#media("a.jpg", width: 50%)')
  })
  it('records nothing for an unchanged value or an emptied absent argument', () => {
    for (const [name, value] of [['media-edit-alt-width', { name: 'alt', text: 'x' }], ['media-edit-alt-width', { name: 'width', percent: 50 }],
      ['media-edit-bare', { name: 'caption', text: '' }]] as const) {
      const { projection, owner, block } = fixture(name)
      const planned = planMediaChange(projection, block, value, owner.snapshot()) as DocumentTransaction
      expect(planned.edits).toEqual([])
      expect(owner.transact(planned).kind).toBe('applied')
      expect(owner.undo()).toBeUndefined()
    }
  })
  it('writes alt text as an escaped string', () => {
    expect(change('media-edit-alt-width', { name: 'alt', text: 'say "hi" \\ ok' }).body).toBe(IMPORT + '#media("a.jpg", alt: "say \\"hi\\" \\\\ ok", width: 50%)')
  })
  it('writes a caption as escaped content', () => {
    expect(change('media-edit-bare', { name: 'caption', text: 'costs $5 [draft]' }).body).toBe(IMPORT + '#media("a.jpg", caption: [costs \\$5 \\[draft\\]])')
  })
  it('writes a caption with a shorthand that reads back as its character', () => {
    const { body } = change('media-edit-bare', { name: 'caption', text: 'Wait...' })
    expect(body).toBe(IMPORT + '#media("a.jpg", caption: [Wait...])')
    const parsed = projectionFixture('media-edit-caption-shorthand')
    expect(parsed.body).toBe(body)
    expect(captionOf(parsed.projection)).toEqual({ kind: 'content', text: 'Wait' + String.fromCharCode(0x2026) })
  })
  it('writes captions that parse back to the text entered', () => {
    const cases: [string, string][] = [
      ['leading-space', ' lead'], ['leading-minus', '-x'], ['leading-plus', '+x'], ['leading-equals', '= x'], ['leading-slash', '/ x'],
      ['enum', '1. one'], ['trailing-backslash', 'a\\'], ['stars', '*bold*'], ['underscores', '_x_'], ['url', 'https://x.org'],
      ['comment', '/*x*/'], ['tab', 'tab\tx'], ['nbsp', String.fromCharCode(0xa0) + 'nb'], ['double-space', 'a  b'],
    ]
    for (const [name, text] of cases) {
      const parsed = projectionFixture(`media-edit-caption-${name}`)
      expect(change('media-edit-bare', { name: 'caption', text }).body, name).toBe(parsed.body)
      expect(captionOf(parsed.projection), name).toEqual({ kind: 'content', text })
    }
  })
  it('refuses a caption with a line break', () => {
    const { projection, owner, block } = fixture('media-edit-bare')
    for (const text of ['a\nb', 'a\rb', 'a\u000bb', 'a\u000cb', 'a\u0085b', 'a\u2028b', 'a\u2029b'])
      expect(rejected(planMediaChange(projection, block, { name: 'caption', text }, owner.snapshot()))).toBe('unsupported_edit')
  })
  it('replaces the source name only', () => {
    const { planned, node, body } = change('media-edit-alt-width', { name: 'source', value: 'b.png' })
    expect(body).toBe(IMPORT + '#media("b.png", alt: "x", width: 50%)')
    expect(planned.edits).toEqual([{ range: node.media.source.valueRange, expected: '"a.jpg"', insert: '"b.png"' }])
    const { projection, owner, block } = fixture('media-edit-bare')
    expect(rejected(planMediaChange(projection, block, { name: 'source', value: '' }, owner.snapshot()))).toBe('unsupported_edit')
  })
  it('keeps the block selected as one undo step', () => {
    const { planned, node } = change('media-edit-bare', { name: 'width', percent: 50 })
    expect(planned).toMatchObject({ origin: 'toolbar', historyGroup: 'media:change:0',
      selection: { anchor: node.range.from, head: node.range.to, affinity: 'after' },
      selectionAfter: { anchor: node.range.from, head: node.range.to + bytes(', width: 50%'), affinity: 'after' } })
  })
  it('accepts only an image media block', () => {
    const youtube = projectionFixture('media-youtube'), video = projectionFixture('media-video')
    expect(rejected(planMediaChange(youtube.projection, blockOf(youtube.projection), { name: 'align', value: 'left' }, session(youtube.body).snapshot()))).toBe('unsupported_edit')
    expect(rejected(planMediaChange(video.projection, blockOf(video.projection), { name: 'align', value: 'left' }, session(video.body).snapshot()))).toBe('unsupported_edit')
    const { projection, owner } = fixture('media-edit-bare')
    for (const block of [0, -1, 2, 0.5]) expect(rejected(planMediaChange(projection, block, { name: 'align', value: 'left' }, owner.snapshot()))).toBe('unsupported_edit')
  })
  it('refuses a stale projection', () => {
    const { projection, owner, block, node } = fixture('media-edit-align')
    owner.transact({ baseRevision: 0, origin: 'source', edits: [{ range: { from: 0, to: 0 }, expected: '', insert: 'x' }], selection: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: 'source' })
    expect(rejected(planMediaChange(projection, block, { name: 'align', value: 'right' }, owner.snapshot()))).toBe('stale_revision')
    // Same revision, but the body no longer has the call at the node's offsets.
    const moved = session('x' + projectionFixture('media-edit-align').body)
    expect(rejected(planMediaChange(projection, block, { name: 'align', value: 'right' }, moved.snapshot()))).toBe('stale_revision')
    const local = { ...projection, nodes: projection.nodes.map(value => value === node ? { ...node, structuralRevision: 0 } : value) }
    expect(rejected(planMediaChange(local, block, { name: 'align', value: 'right' }, session(projectionFixture('media-edit-align').body).snapshot()))).toBe('stale_revision')
  })
  it('refuses an append point inside a character', () => {
    const { projection, owner, block, node } = fixture('media-edit-multibyte')
    const inside = bytes(IMPORT + '#media("a.jpg", alt: "') + 1
    const forged = { ...projection, nodes: projection.nodes.map(value => value === node ? { ...node, media: { ...node.media, appendAt: inside } } : value) }
    expect(rejected(planMediaChange(forged, block, { name: 'width', percent: 50 }, owner.snapshot()))).toBe('stale_revision')
  })
})

describe('planMediaRemove', () => {
  it('removes the block and one separator', () => {
    const { planned, body } = remove('media-edit-remove')
    expect(body).toBe(IMPORT + 'a\n\nb')
    expect(planned).toMatchObject({ origin: 'toolbar', historyGroup: 'media:remove:0', selectionAfter: { anchor: bytes(IMPORT + 'a\n\n'), head: bytes(IMPORT + 'a\n\n'), affinity: 'after' } })
  })
  it('keeps a comment next to a removed block', () => {
    expect(remove('media-edit-remove-comment').body).toBe(IMPORT + 'a\n\n// note\n\nb')
  })
  it('takes the separator before a block at the end', () => {
    expect(remove('media-edit-remove-last').body).toBe(IMPORT + 'a\n')
  })
  it('keeps the blank line when the line break before is single', () => {
    expect(remove('media-edit-remove-single-break').body).toBe(IMPORT + 'a\n\nb')
  })
  it('counts a CRLF as one line break', () => {
    expect(remove('media-edit-remove-crlf').body).toBe('#import "sakka.typ": media\r\n\r\na\r\n\r\n\r\nb')
  })
  it('writes one separator in place of both runs', () => {
    const { planned } = remove('media-edit-remove')
    expect(planned.edits).toEqual([{ range: { from: bytes(IMPORT + 'a'), to: bytes(IMPORT + 'a\n\n#media("x.jpg")\n\n') }, expected: '\n\n#media("x.jpg")\n\n', insert: '\n\n' }])
  })
  it('keeps paragraphs apart when both line breaks are single', () => {
    const { planned, body } = remove('media-edit-remove-single-both')
    expect(body).toBe(IMPORT + 'a\n\nb')
    expect(planned.selectionAfter).toEqual({ anchor: bytes(IMPORT + 'a\n\n'), head: bytes(IMPORT + 'a\n\n'), affinity: 'after' })
  })
  it('keeps the indentation of a list after the block', () => {
    const { body } = remove('media-edit-remove-indented-list')
    const parsed = projectionFixture('media-edit-removed-indented-list')
    expect(body).toBe(parsed.body)
    expect(blocksOf(parsed.projection)).toEqual([['paragraph', 'a'], ['listItem', 'x'], ['listItem', 'y']])
  })
  it('refuses to remove a block between a list item and an indented line', () => {
    for (const name of ['media-edit-remove-indent', 'media-edit-remove-indent-plus', 'media-edit-remove-indent-enum', 'media-edit-remove-indent-term',
      'media-edit-remove-indent-comment', 'media-edit-remove-indent-blank', 'media-edit-remove-indent-line-comment']) {
      const { projection, owner, block } = fixture(name)
      expect(rejected(planMediaRemove(projection, block, owner.snapshot())), name).toBe('unsupported_edit')
    }
  })
  it('reads an indented line after a list item and a comment line as part of the list item', () => {
    // One node holds the import, the list item, the comment and the indented line.
    expect(projectionFixture('list-item-comment-then-indented-line').projection.nodes.map(node => node.kind)).toEqual(['opaque'])
  })
  it('removes a block after a list item when the next line is not indented', () => {
    const { body } = remove('media-edit-remove-after-item')
    const parsed = projectionFixture('media-edit-removed-indent')
    expect(body).toBe(parsed.body)
    expect(blocksOf(parsed.projection)).toEqual([['listItem', 'a'], ['paragraph', 'more']])
  })
  it('keeps the longer run of blank lines', () => {
    expect(remove('media-edit-remove-long-blank').body).toBe(IMPORT + 'a\n\n\nb')
  })
  it('keeps the longer run after the block', () => {
    expect(remove('media-edit-remove-long-after').body).toBe(IMPORT + 'a\n\n\n\nb')
  })
  it('takes the run after a block at the body start', () => {
    // Parsed bodies always hold the import first, so this projection is the parsed block moved to byte 0.
    const { projection, node } = fixture('media-edit-remove'), offset = -node.range.from
    const moved: MediaNode = { ...node, range: { from: 0, to: node.range.to + offset }, contentRange: { from: node.range.to + offset, to: node.range.to + offset }, media: moveMedia(node.media, offset) }
    for (const [body, result] of [['#media("x.jpg")\n\nb', 'b'], ['#media("x.jpg")\n\n  b', '  b']]) {
      const owner = session(body!)
      const local: Projection = { ...projection, byteLength: bytes(body!), nodes: [moved], sakkaImport: undefined }
      const planned = planMediaRemove(local, 0, owner.snapshot()) as DocumentTransaction
      expect((owner.transact(planned) as AppliedTransaction).document.body).toBe(result)
      expect(planned.selectionAfter).toEqual({ anchor: 0, head: 0, affinity: 'after' })
    }
  })
  it('removes a youtube block and keeps the import', () => {
    expect(remove('media-youtube').body).toBe('#import "sakka.typ": youtube')
  })
  it('refuses a stale projection or a block that is not media', () => {
    const { projection, owner, block } = fixture('media-edit-remove')
    expect(rejected(planMediaRemove(projection, 0, owner.snapshot()))).toBe('unsupported_edit')
    expect(rejected(planMediaRemove(projection, 1, owner.snapshot()))).toBe('unsupported_edit')
    expect(rejected(planMediaRemove({ ...projection, revision: 1 }, block, owner.snapshot()))).toBe('stale_revision')
  })
})

describe('mediaControls', () => {
  it('reads every control as sakka.typ does', () => {
    expect(mediaControls(fixture('media-edit-controls').node)).toEqual({ name: 'cat.png', align: 'center', fit: 'contain', widthPercent: 34, scaling: 'pixelated', alt: 'A cat', caption: 'On the mat', decorative: false })
  })
  it('fills in the defaults', () => {
    expect(mediaControls(fixture('media-edit-bare').node)).toEqual({ name: 'a.jpg', align: 'left', fit: 'cover', scaling: 'smooth', alt: '', caption: '', decorative: false })
    expect(mediaControls(fixture('media-edit-align').node)).toMatchObject({ align: 'left', alt: 'x' })
  })
})

// The two decorative fixtures are `#media("a.png", decorative: true)` and `#media("a.png", alt: "A cat", decorative: false)`;
// expectations are written against each fixture's own body, so they hold whatever comes before the call.
describe('the decorative flag', () => {
  const DECORATIVE = 'media-decorative', NOT_DECORATIVE = 'media-alt-decorative-false'
  it('reads the decorative argument into the controls', () => {
    expect(mediaControls(fixture(DECORATIVE).node)).toMatchObject({ name: 'a.png', decorative: true, alt: '' })
    expect(mediaControls(fixture(NOT_DECORATIVE).node)).toMatchObject({ name: 'a.png', decorative: false, alt: 'A cat' })
    expect(mediaControls(fixture('media-edit-alt-width').node).decorative).toBe(false)
  })
  it('decorative_change_writes_flag_and_drops_alt', () => {
    expect(change('media-edit-alt-width', { name: 'decorative', value: true }).body).toBe(IMPORT + '#media("a.jpg", decorative: true, width: 50%)')
    expect(change('media-edit-bare', { name: 'decorative', value: true }).body).toBe(IMPORT + '#media("a.jpg", decorative: true)')
    const { body } = fixture(NOT_DECORATIVE)
    const { planned, body: changed } = change(NOT_DECORATIVE, { name: 'decorative', value: true })
    expect(changed).toBe(body.replace('#media("a.png", alt: "A cat", decorative: false)', '#media("a.png", decorative: true)'))
    // Edits run in source order: the alt text first, then the flag's value.
    expect(planned.edits.map(edit => edit.insert)).toEqual(['', 'true'])
  })
  it('undecorative_change_removes_flag', () => {
    const { body } = fixture(DECORATIVE)
    expect(change(DECORATIVE, { name: 'decorative', value: false }).body).toBe(body.replace('#media("a.png", decorative: true)', '#media("a.png")'))
    const plain = fixture(NOT_DECORATIVE)
    expect(change(NOT_DECORATIVE, { name: 'decorative', value: false }).body).toBe(plain.body.replace(', decorative: false', ''))
  })
  it('records nothing when the flag is already as asked', () => {
    for (const [name, value] of [[DECORATIVE, true], ['media-edit-bare', false]] as const) {
      const { projection, owner, block } = fixture(name)
      const planned = planMediaChange(projection, block, { name: 'decorative', value }, owner.snapshot()) as DocumentTransaction
      expect(planned.edits).toEqual([])
    }
  })
  it('refuses a value that is not a boolean', () => {
    const { projection, owner, block } = fixture('media-edit-bare')
    expect(rejected(planMediaChange(projection, block, { name: 'decorative', value: 'yes' } as unknown as MediaChange, owner.snapshot()))).toBe('unsupported_edit')
  })
})
