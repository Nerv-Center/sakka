import { describe, it, expect } from 'vitest'
import { useConfirmAction } from './useConfirmAction'

describe('useConfirmAction', () => {
  it('request/execute/cancel round-trip for an object payload', async () => {
    const { pending, loading, request, cancel, execute } = useConfirmAction<{ id: number }>()
    expect(pending.value).toBeNull()

    request({ id: 1 })
    expect(pending.value).toEqual({ id: 1 })

    const seen: number[] = []
    await execute(async (item) => { seen.push(item.id) })
    expect(seen).toEqual([1])
    expect(pending.value).toBeNull()
    expect(loading.value).toBe(false)

    // cancel() clears pending without running the action
    request({ id: 2 })
    cancel()
    expect(pending.value).toBeNull()
  })

  it('execute leaves pending set and rethrows when the action fails', async () => {
    const action = useConfirmAction<{ id: number }>()
    action.request({ id: 5 })
    await expect(action.execute(async () => { throw new Error('boom') })).rejects.toThrow('boom')
    expect(action.pending.value).toEqual({ id: 5 })
    expect(action.loading.value).toBe(false)
  })

  it('a void-payload action still runs — pending flips to non-null on request and the action executes (regression)', async () => {
    // T = void models a confirm flow with no per-item data (e.g. "remove my
    // authenticator app"). request()'s only legal argument is `undefined`,
    // so `pending.value` becomes `undefined` — falsy, same as the `null`
    // "nothing pending" sentinel. If execute() (or a caller's `v-if`) ever
    // guards on truthiness instead of `=== null`/`!== null`, a void-payload
    // confirm can never fire its action.
    const { pending, request, execute } = useConfirmAction<void>()
    expect(pending.value).toBeNull()

    request(undefined)
    expect(pending.value).toBeUndefined()
    expect(pending.value).not.toBeNull() // still "pending" — distinct from the initial null

    let ran = false
    await execute(async () => { ran = true })
    expect(ran).toBe(true)
    expect(pending.value).toBeNull()
  })
})
