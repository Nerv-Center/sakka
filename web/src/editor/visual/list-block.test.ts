import { describe, expect, it } from 'vitest'
import { planListBlock } from './list-block'
import { parseBody } from './syntax-test-parser'
import { createSourceSession } from './source-session'
import type { DocumentDraft, DocumentTransaction } from './document-types'
import type { EditableNode, Projection } from './types'

const RULE = '#line(length: 100%)'
function session(body: string) {
  const document: DocumentDraft = { body, frontmatter: { raw: '', bodySeparator: '\n\n' }, metadata: { title: 'T', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
    visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null }, tableSources: [] }
  return createSourceSession(document)
}
/** The body after `id` with a collapsed caret at `at`, and the caret after it; undefined when the planner leaves the command alone. */
function run(body: string, id: string, at: number, projection: Projection = parseBody(body)) {
  const owner = session(body), plan = planListBlock(projection, { kind: 'snippet', id }, { anchor: at, head: at, affinity: 'after' }, owner.snapshot())
  if (plan === undefined) return undefined
  expect(plan).not.toHaveProperty('kind', 'rejected')
  const result = owner.transact(plan as DocumentTransaction)
  expect(result.kind).toBe('applied')
  return { body: owner.snapshot().document.body, caret: (plan as DocumentTransaction).selectionAfter?.head }
}

describe('a block command with the caret in a list item ends the list there', () => {
  it('replaces an empty item in the middle of a list, and the items after it start a new list', () => {
    expect(run('- a\n- \n- c', 'hr', 6)?.body).toBe(`- a\n\n${RULE}\n\n- c`)
    expect(run('+ a\n+ \n+ c', 'hr', 6)?.body).toBe(`+ a\n\n${RULE}\n\n+ c`)
  })
  it('replaces a list holding only an empty item', () => {
    expect(run('- ', 'quote', 2)).toEqual({ body: '#quote[]', caret: 7 })
    expect(run('- ', 'hr', 2)).toEqual({ body: `${RULE}\n\n`, caret: 21 })
  })
  it('goes after an item with text in the middle of a list', () => {
    expect(run('- a\n- b\n- c', 'hr', 7)?.body).toBe(`- a\n- b\n\n${RULE}\n\n- c`)
    expect(run('- a\n- b\n- c', 'quote', 6)).toEqual({ body: '- a\n- b\n\n#quote[]\n\n- c', caret: 16 })
  })
  it('goes after the last item, with the caret at the start of what follows it', () => {
    // At the end of the body an empty paragraph follows the divider to hold the caret.
    expect(run('- a\n- b', 'hr', 7)).toEqual({ body: `- a\n- b\n\n${RULE}\n\n`, caret: 30 })
    expect(run('- a\n- b\n\nAfter', 'hr', 7)).toEqual({ body: `- a\n- b\n\n${RULE}\n\nAfter`, caret: 30 })
  })
  it('writes a Typst block on lines of its own', () => {
    expect(run('- a\n- b', 'codeblock', 3)).toEqual({ body: '- a\n\n```\n\n```\n\n- b', caret: 8 })
  })
  it('ends a nested list at its item too', () => {
    // The parser shows a nested list as Typst; a nested item the view could hold is built here.
    const nested = (body: string, from: number, text: string): Projection => {
      const node: EditableNode = { kind: 'editable', range: { from, to: from + 2 + text.length }, text, role: 'listItem', ordered: false,
        prefixRange: { from, to: from + 2 }, contentRange: { from: from + 2, to: from + 2 + text.length } }
      return { revision: 0, mode: 'visual', byteLength: body.length, diagnostics: [], nodes: [{ kind: 'opaque', range: { from: 0, to: from }, reason: 'unsupported_syntax' }, node,
        { kind: 'opaque', range: { from: node.range.to, to: body.length }, reason: 'unsupported_syntax' }] }
    }
    expect(run('- a\n  - b\n- c', 'hr', 9, nested('- a\n  - b\n- c', 6, 'b'))?.body).toBe(`- a\n  - b\n\n${RULE}\n\n- c`)
    expect(run('- a\n  - \n- c', 'hr', 8, nested('- a\n  - \n- c', 6, ''))?.body).toBe(`- a\n\n${RULE}\n\n- c`)
  })
  it('leaves commands outside a list item, and other commands, to the caret', () => {
    expect(run('Text', 'hr', 2)).toBeUndefined()
    expect(run('- a', 'h1', 3)).toBeUndefined()
  })
})
