import { expect, it } from 'vitest'
import { insertSourceTable } from './source-table'
import { createSourceSession } from '../../editor/visual/source-session'
import { documentFixture } from './test-fixtures'
it('inserts at the exact source caret inside unknown Typst and undoes as one operation', () => {
  const original = '#custom[before 🙂 after]\r\n// untouched', session = createSourceSession(documentFixture(original))
  const at = new TextEncoder().encode('#custom[before 🙂').length
  const result = insertSourceTable(session, { anchor: at, head: at, affinity: 'after' }, { header: true, rows: [[[ { kind: 'text', text: '001' } ]]] })
  expect(result.kind).toBe('applied')
  expect(session.snapshot().document.body).toContain('#custom[before 🙂#table(')
  expect(session.snapshot().document.body).toContain('[001]')
  expect(session.snapshot().document.body).toMatch(/ after\]\r\n\/\/ untouched$/)
  session.undo(); expect(session.snapshot().document.body).toBe(original)
})