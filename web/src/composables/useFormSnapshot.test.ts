import { describe, it, expect } from 'vitest'
import { ref } from 'vue'
import { useFormSnapshot } from './useFormSnapshot'

describe('useFormSnapshot', () => {
  it('is not dirty before the first snapshot', () => {
    const name = ref('a')
    const { isDirty } = useFormSnapshot(() => [name.value])
    expect(isDirty.value).toBe(false)
  })

  it('is not dirty immediately after takeSnapshot', () => {
    const name = ref('a')
    const { isDirty, takeSnapshot } = useFormSnapshot(() => [name.value])
    takeSnapshot()
    expect(isDirty.value).toBe(false)
  })

  it('becomes dirty when a tracked value changes after the snapshot', () => {
    const name = ref('a')
    const { isDirty, takeSnapshot } = useFormSnapshot(() => [name.value])
    takeSnapshot()
    name.value = 'b'
    expect(isDirty.value).toBe(true)
  })

  it('clears dirty after re-snapshotting (e.g. a successful save)', () => {
    const name = ref('a')
    const { isDirty, takeSnapshot } = useFormSnapshot(() => [name.value])
    takeSnapshot()
    name.value = 'b'
    expect(isDirty.value).toBe(true)
    takeSnapshot()
    expect(isDirty.value).toBe(false)
  })

  it('detects array (e.g. tags) changes by shallow comparison', () => {
    const tags = ref<string[]>(['a', 'b'])
    const { isDirty, takeSnapshot } = useFormSnapshot(() => [tags.value])
    takeSnapshot()
    tags.value = ['a', 'b', 'c']
    expect(isDirty.value).toBe(true)
  })

  // Regression: reading isDirty BEFORE the first takeSnapshot — as the editor's
  // always-rendered LeftAppRail does during the initial `loading` render —
  // must not permanently cache it false. The computed used to early-return on
  // `!hasSnapshot` before reading any reactive value, so it tracked no deps and
  // never re-evaluated once takeSnapshot() ran, leaving the Save button disabled
  // and Ctrl+S a no-op for the whole edit session.
  it('tracks changes even when isDirty was evaluated before the first snapshot', () => {
    const name = ref('a')
    const { isDirty, takeSnapshot } = useFormSnapshot(() => [name.value])
    // Force an early evaluation while no snapshot exists yet.
    expect(isDirty.value).toBe(false)
    takeSnapshot()
    name.value = 'b'
    expect(isDirty.value).toBe(true)
  })
})
