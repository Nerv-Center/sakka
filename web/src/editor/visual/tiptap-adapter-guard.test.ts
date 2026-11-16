// Every edit path of the writing view goes through the marker check: with the check refusing
// everything, each path must report the refusal and leave the body as it was.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Editor } from '@tiptap/core'
import { NodeSelection } from '@tiptap/pm/state'
import { gluesMarker } from './marker-guard'
import { projectionFixture } from './test-projections'
import { tableFixture } from './table-test-fixtures'
import { destroyFixtures, fixture } from './tiptap-adapter-test-support'

vi.mock('./marker-guard', async original => {
  const actual = await original<typeof import('./marker-guard')>()
  return { ...actual, gluesMarker: vi.fn(actual.gluesMarker) }
})
const guard = vi.mocked(gluesMarker)
beforeEach(() => { guard.mockClear(); guard.mockReturnValue(true) })
afterEach(() => { guard.mockReset(); destroyFixtures() })

function refused(session: { snapshot(): { document: { body: string } } }, rejected: ReturnType<typeof vi.fn>, body: string) {
  expect(guard).toHaveBeenCalled()
  expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ kind: 'rejected', code: 'unsupported_edit' }))
  expect(session.snapshot().document.body).toBe(body)
}

describe('every edit path goes through the marker check', () => {
  it('a table command', () => {
    const f = tableFixture([['A', 'B'], ['C', 'D']], { header: true })
    const { bridge, session, rejected } = fixture(f.body, f.projection)
    expect(bridge.table({ kind: 'style', preset: 'grid' }, 0)).toBe(false)
    refused(session, rejected, f.body)
  })

  it('a table import', () => {
    const { bridge, session, rejected } = fixture('', { revision: 0, mode: 'visual', byteLength: 0, diagnostics: [], nodes: [{ kind: 'editable', range: { from: 0, to: 0 }, text: '' }] })
    expect(bridge.importTable({ header: false, rows: [[[{ kind: 'text', text: 'a' }]]] })).toBe(false)
    refused(session, rejected, '')
  })

  it('a picture change', () => {
    const { body, projection } = projectionFixture('media-edit-text-after')
    const { editor, bridge, session, rejected } = fixture(body, projection)
    selectMedia(editor)
    const block = projection.nodes.findIndex(node => node.kind === 'editable' && node.role === 'media')
    expect(bridge.changeMedia(block, { name: 'width', percent: 50 })).toBe(false)
    refused(session, rejected, body)
  })
})

function selectMedia(editor: Editor) {
  let at = -1
  editor.state.doc.forEach((node, offset) => { if (node.type.name === 'sourceMedia') at = offset })
  editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, at)))
}
