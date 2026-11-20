/** planSourceCommand: where Divider writes its line, and where the caret goes after it. */
import { describe, expect, it } from 'vitest'
import { runSourceCommand } from './source-commands'
import { createSourceSession } from './source-session'
import type { DocumentDraft } from './document-types'

const RULE = '#line(length: 100%)'
/** The body after Divider with a collapsed caret at byte `at`, and the caret after it. */
function divider(body: string, at: number) {
  const document: DocumentDraft = { body, frontmatter: { raw: '', bodySeparator: '\n\n' }, metadata: { title: 'T', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
    visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null }, tableSources: [] }
  const owner = createSourceSession(document)
  const result = runSourceCommand({ kind: 'snippet', id: 'hr' }, { anchor: at, head: at, affinity: 'after' }, owner)
  if (result.kind === 'rejected') throw new Error(`Divider was refused: ${result.code}`)
  return { body: owner.snapshot().document.body, caret: result.selectionAfter.head }
}

describe('Divider writes its line on lines of its own', () => {
  it('after the text before the caret, with an empty paragraph after it for the caret at the end of the body', () => {
    expect(divider('First', 5)).toEqual({ body: `First\n\n${RULE}\n\n`, caret: 28 })
  })
  it('splits the paragraph at a caret inside its text, with the caret at the start of the text after it', () => {
    expect(divider('First', 2)).toEqual({ body: `Fi\n\n${RULE}\n\nrst`, caret: 25 })
  })
  it('between two paragraphs, with the caret at the start of the second', () => {
    expect(divider('First\n\nSecond', 7)).toEqual({ body: `First\n\n${RULE}\n\nSecond`, caret: 28 })
    expect(divider('First\n\nSecond', 5)).toEqual({ body: `First\n\n${RULE}\n\nSecond`, caret: 28 })
  })
  it('in an empty paragraph at the end of the body, with an empty paragraph after it for the caret', () => {
    expect(divider('First\n\n', 7)).toEqual({ body: `First\n\n${RULE}\n\n`, caret: 28 })
    expect(divider('', 0)).toEqual({ body: `${RULE}\n\n`, caret: 21 })
  })
  it('at the start of the body, before its text', () => {
    expect(divider('First', 0)).toEqual({ body: `${RULE}\n\nFirst`, caret: 21 })
  })
  it('keeps the CRLF line endings of the body', () => {
    expect(divider('First\r\n\r\nSecond', 5)).toEqual({ body: `First\r\n\r\n${RULE}\r\n\r\nSecond`, caret: 32 })
  })
})
