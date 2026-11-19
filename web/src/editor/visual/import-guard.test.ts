import { describe, expect, it } from 'vitest'
import { breaksSakkaImport } from './import-guard'
import { projectionFixture } from './test-projections'
import type { RawEdit } from './types'

// '#import "sakka.typ": media\n\nFirst\n\n#media("cat.png")\n\nSecond': the import is bytes 0 to 26, the picture 35 to 52.
const { body, projection } = projectionFixture('media-upload-one')
const edit = (from: number, to: number, insert: string): RawEdit => ({ range: { from, to }, expected: body.slice(from, to), insert })

describe('the sakka.typ import guard', () => {
  it('lets edits away from the import through', () => {
    expect(breaksSakkaImport(projection, body, [edit(28, 33, 'Changed')])).toBe(false)
    expect(breaksSakkaImport(projection, body, [edit(28, 28, 'X')])).toBe(false)
  })
  it('refuses text glued to either end of the import line', () => {
    expect(breaksSakkaImport(projection, body, [edit(26, 26, 'X')])).toBe(true)
    expect(breaksSakkaImport(projection, body, [edit(0, 0, 'X')])).toBe(true)
    expect(breaksSakkaImport(projection, body, [edit(26, 28, '')])).toBe(true)
  })
  it('lets a new line before or after the import and a new name in its list through', () => {
    expect(breaksSakkaImport(projection, body, [edit(0, 0, 'Intro\n\n')])).toBe(false)
    expect(breaksSakkaImport(projection, body, [edit(26, 26, '\n\nNote')])).toBe(false)
    expect(breaksSakkaImport(projection, body, [edit(26, 26, ', youtube')])).toBe(false)
  })
  it('refuses an edit inside the import', () => {
    expect(breaksSakkaImport(projection, body, [edit(8, 10, '')])).toBe(true)
    expect(breaksSakkaImport(projection, body, [edit(20, 20, 'x')])).toBe(true)
  })
  it('removes the whole import only once no picture needs it', () => {
    expect(breaksSakkaImport(projection, body, [edit(0, 28, '')])).toBe(true)
    expect(breaksSakkaImport(projection, body, [edit(0, 28, ''), edit(33, 52, '')])).toBe(false)
  })
})
