import { describe, expect, it } from 'vitest'
import { createHeldInput, type KeyStroke } from './held-input'

const stroke = (key: string): KeyStroke => ({ key, code: '', shiftKey: false, ctrlKey: false, altKey: false, metaKey: false })

describe('held input', () => {
  it('joins consecutive text and keeps the last of consecutive selections', () => {
    const held = createHeldInput()
    held.push({ kind: 'text', text: 'on' }); held.push({ kind: 'text', text: 'e' })
    held.push({ kind: 'select', at: { anchor: 1, head: 1, revision: 0 } }); held.push({ kind: 'select', at: { anchor: 4, head: 4, revision: 0 } })
    expect(held.size).toBe(2)
    expect(held.peek()).toEqual({ kind: 'text', text: 'one' })
    held.shift()
    expect(held.peek()).toEqual({ kind: 'select', at: { anchor: 4, head: 4, revision: 0 } })
  })
  it('refuses a step past the step limit and text past the byte limit', () => {
    const held = createHeldInput({ steps: 2, bytes: 4 })
    expect(held.push({ kind: 'key', stroke: stroke('ArrowLeft'), edits: false })).toBe(true)
    expect(held.push({ kind: 'text', text: 'abcd' })).toBe(true)
    expect(held.push({ kind: 'text', text: 'e' })).toBe(false)
    expect(held.push({ kind: 'key', stroke: stroke('Enter'), edits: true })).toBe(false)
    expect(held.size).toBe(2)
  })
  it('maps a held caret after text inserted at it, and a range around text inserted at its ends', () => {
    const held = createHeldInput()
    held.push({ kind: 'text', text: 'x' })
    held.changed(3, [{ range: { from: 5, to: 5 }, expected: '', insert: 'abc' }])
    expect(held.place({ anchor: 5, head: 5, revision: 3 })).toEqual({ anchor: 5, head: 5, affinity: 'after' })
    expect(held.place({ anchor: 5, head: 5, revision: 2 })).toEqual({ anchor: 8, head: 8, affinity: 'after' })
    expect(held.place({ anchor: 9, head: 5, revision: 2 })).toEqual({ anchor: 12, head: 8, affinity: 'after' })
    held.changed(4, [{ range: { from: 12, to: 12 }, expected: '', insert: 'yz' }])
    expect(held.place({ anchor: 5, head: 9, revision: 2 })).toEqual({ anchor: 8, head: 12, affinity: 'after' })
  })
  it('forgets the changes once the queue is empty', () => {
    const held = createHeldInput()
    held.push({ kind: 'text', text: 'x' })
    held.changed(1, [{ range: { from: 0, to: 0 }, expected: '', insert: 'abc' }])
    held.shift()
    held.push({ kind: 'text', text: 'y' })
    expect(held.place({ anchor: 0, head: 0, revision: 0 })).toEqual({ anchor: 0, head: 0, affinity: 'after' })
  })
  it('summarizes a discarded queue as its text and a count of its other edits', () => {
    const held = createHeldInput()
    held.push({ kind: 'text', text: 'one' }); held.push({ kind: 'key', stroke: stroke('ArrowLeft'), edits: false })
    held.push({ kind: 'text', text: 'X' }); held.push({ kind: 'key', stroke: stroke('Enter'), edits: true })
    held.push({ kind: 'text', text: 'two' }); held.push({ kind: 'call', run: () => true })
    held.push({ kind: 'select', at: { anchor: 0, head: 0, revision: 0 } })
    expect(held.discard()).toEqual({ text: 'oneX two', other: 2 })
    expect(held.size).toBe(0)
  })
})
