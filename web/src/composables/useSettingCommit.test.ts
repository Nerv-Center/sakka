import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { effectScope } from 'vue'

vi.mock('@/api/client', () => ({
  patchInstanceSettings: vi.fn(),
  patchUserSettings: vi.fn(),
  patchSpaceSettings: vi.fn(),
}))
import { patchInstanceSettings, patchUserSettings } from '@/api/client'
import { useSettingCommit, TICK_MS, SAVED_DWELL_MS } from './useSettingCommit'
import { INSTANCE_SCOPE, USER_SCOPE } from '@/settings/scope'
import { recordRestartPending, restartPending } from '@/settings/restart'

const ok = (restart: string[] = []) => vi.mocked(patchInstanceSettings).mockResolvedValueOnce({ values: {}, restart_required: restart })
const fail = (msg = "'site.title': must not be empty") => vi.mocked(patchInstanceSettings).mockRejectedValueOnce(new Error(msg))

beforeEach(() => { vi.useFakeTimers(); vi.mocked(patchInstanceSettings).mockReset(); recordRestartPending([]) })
afterEach(() => { vi.useRealTimers() })

describe('atomic mode', () => {
  it('can retain Saved feedback and undo an atomic change when requested', async () => {
    ok(); ok()
    const c = useSettingCommit<boolean>({ scope: INSTANCE_SCOPE, key: 'crawler.honeypot', initial: false, mode: 'atomic', undoable: true })
    const saving = c.commit(true)
    expect(c.value.value).toBe(true)
    await saving
    expect(c.state.value).toBe('saved')
    await c.undo()
    expect(c.stored.value).toBe(false)
    expect(patchInstanceSettings).toHaveBeenLastCalledWith({ 'crawler.honeypot': false })
    await vi.advanceTimersByTimeAsync(SAVED_DWELL_MS)
    expect(c.state.value).toBe('idle')
  })

  it('sets the value optimistically, patches one key, stays silent on success', async () => {
    ok()
    const c = useSettingCommit<boolean>({ scope: INSTANCE_SCOPE, key: 'media.convert.webp', initial: false, mode: 'atomic' })
    const p = c.commit(true)
    expect(c.value.value).toBe(true)
    expect(c.state.value).toBe('saving')
    await p
    expect(patchInstanceSettings).toHaveBeenCalledWith({ 'media.convert.webp': true })
    expect(c.state.value).toBe('idle')
    expect(c.stored.value).toBe(true)
  })

  it('keeps the value it sent, whatever the response holds for the key', async () => {
    vi.mocked(patchInstanceSettings).mockResolvedValueOnce({ values: { 'media.convert.webp': false }, restart_required: [] })
    const c = useSettingCommit<boolean>({ scope: INSTANCE_SCOPE, key: 'media.convert.webp', initial: false, mode: 'atomic' })
    await c.commit(true)
    expect(c.stored.value).toBe(true)
    expect(c.value.value).toBe(true)
  })

  it('reverts and exposes the server message on failure', async () => {
    fail('the server is not reachable')
    const c = useSettingCommit<boolean>({ scope: INSTANCE_SCOPE, key: 'media.convert.webp', initial: false, mode: 'atomic' })
    await c.commit(true)
    expect(c.value.value).toBe(false)
    expect(c.state.value).toBe('error')
    expect(c.error.value).toBe('the server is not reachable')
  })

  it('ignores a second action while busy', async () => {
    let resolve!: (v: { values: Record<string, unknown>; restart_required: string[] }) => void
    vi.mocked(patchInstanceSettings).mockReturnValueOnce(new Promise(r => { resolve = r }))
    const c = useSettingCommit<boolean>({ scope: INSTANCE_SCOPE, key: 'media.convert.webp', initial: false, mode: 'atomic' })
    const first = c.commit(true)
    await c.commit(false)
    expect(patchInstanceSettings).toHaveBeenCalledTimes(1)
    expect(c.value.value).toBe(true)
    resolve({ values: {}, restart_required: [] })
    await first
  })

  it('an unchanged value is a no-op', async () => {
    const c = useSettingCommit<boolean>({ scope: INSTANCE_SCOPE, key: 'media.convert.webp', initial: true, mode: 'atomic' })
    await c.commit(true)
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })

  it('takes the restart list from an instance response', async () => {
    ok(['base_url'])
    const c = useSettingCommit<string>({ scope: INSTANCE_SCOPE, key: 'base_url', initial: 'a', mode: 'atomic' })
    await c.commit('b')
    expect(restartPending.value).toEqual(['base_url'])
  })

  it('clears the restart list when the server reports none, as after a value is put back', async () => {
    recordRestartPending(['base_url'])
    ok([])
    const c = useSettingCommit<string>({ scope: INSTANCE_SCOPE, key: 'base_url', initial: 'b', mode: 'atomic' })
    await c.commit('a')
    expect(restartPending.value).toEqual([])
  })

  it('leaves the restart list alone on a user settings save', async () => {
    recordRestartPending(['base_url'])
    vi.mocked(patchUserSettings).mockResolvedValueOnce({ values: {}, restart_required: [] })
    const c = useSettingCommit<boolean>({ scope: USER_SCOPE, key: 'vim-mode', initial: false, mode: 'atomic' })
    await c.commit(true)
    expect(restartPending.value).toEqual(['base_url'])
  })

  it('calls onSuccess after a successful commit only', async () => {
    const onSuccess = vi.fn()
    fail(); ok()
    const c = useSettingCommit<boolean>({ scope: INSTANCE_SCOPE, key: 'media.convert.webp', initial: false, mode: 'atomic', onSuccess })
    await c.commit(true)
    expect(onSuccess).not.toHaveBeenCalled()
    await c.commit(true)
    expect(onSuccess).toHaveBeenCalledWith(true)
  })
})

describe('text mode', () => {
  it('keeps text typed while an earlier draft is saving', async () => {
    let resolve!: (v: { values: Record<string, unknown>; restart_required: string[] }) => void
    vi.mocked(patchInstanceSettings).mockReturnValueOnce(new Promise(r => { resolve = r }))
    const c = useSettingCommit<string>({ scope: INSTANCE_SCOPE, key: 'site.title', initial: 'Old', mode: 'text' })

    c.value.value = 'First draft'
    const saving = c.commit('First draft')
    c.value.value = 'Second draft'
    resolve({ values: {}, restart_required: [] })
    await saving

    expect(c.stored.value).toBe('First draft')
    expect(c.value.value).toBe('Second draft')
  })

  it('keeps the draft on failure and exposes retry', async () => {
    fail()
    const c = useSettingCommit<string>({ scope: INSTANCE_SCOPE, key: 'site.title', initial: 'Old', mode: 'text' })
    c.value.value = ''
    await c.commit('')
    expect(c.value.value).toBe('')
    expect(c.stored.value).toBe('Old')
    expect(c.state.value).toBe('error')
    expect(c.error.value).toBe("'site.title': must not be empty")
    ok()
    await c.retry()
    expect(c.state.value).toBe('saved')
    expect(c.stored.value).toBe('')
  })

  it('shows the tick for TICK_MS and saved for SAVED_DWELL_MS, then idles', async () => {
    ok()
    const c = useSettingCommit<string>({ scope: INSTANCE_SCOPE, key: 'site.title', initial: 'Old', mode: 'text' })
    await c.commit('New')
    expect(c.state.value).toBe('saved')
    expect(c.tick.value).toBe(true)
    await vi.advanceTimersByTimeAsync(TICK_MS)
    expect(c.tick.value).toBe(false)
    expect(c.state.value).toBe('saved')
    await vi.advanceTimersByTimeAsync(SAVED_DWELL_MS - TICK_MS)
    expect(c.state.value).toBe('idle')
  })

  it('undo commits the previous value through the same path', async () => {
    ok(); ok()
    const c = useSettingCommit<string>({ scope: INSTANCE_SCOPE, key: 'site.title', initial: 'Old', mode: 'text' })
    await c.commit('New')
    await c.undo()
    expect(patchInstanceSettings).toHaveBeenLastCalledWith({ 'site.title': 'Old' })
    expect(c.stored.value).toBe('Old')
    expect(c.value.value).toBe('Old')
  })

  it('shows the value the server stored when it differs from what was typed', async () => {
    vi.mocked(patchInstanceSettings).mockResolvedValueOnce({ values: { base_url: 'https://example.com' }, restart_required: [] })
    const onSuccess = vi.fn()
    const c = useSettingCommit<string>({ scope: INSTANCE_SCOPE, key: 'base_url', initial: 'https://old.example', mode: 'text', onSuccess })
    c.value.value = 'https://example.com/'
    await c.commit('https://example.com/')
    expect(patchInstanceSettings).toHaveBeenCalledWith({ base_url: 'https://example.com/' })
    expect(c.stored.value).toBe('https://example.com')
    expect(c.value.value).toBe('https://example.com')
    expect(onSuccess).toHaveBeenCalledWith('https://example.com')
  })

  it('keeps a newer draft over the stored value of an earlier save', async () => {
    let resolve!: (v: { values: Record<string, unknown>; restart_required: string[] }) => void
    vi.mocked(patchInstanceSettings).mockReturnValueOnce(new Promise(r => { resolve = r }))
    const c = useSettingCommit<string>({ scope: INSTANCE_SCOPE, key: 'base_url', initial: 'https://old.example', mode: 'text' })
    c.value.value = 'https://example.com/'
    const saving = c.commit('https://example.com/')
    c.value.value = 'https://newer.example'
    resolve({ values: { base_url: 'https://example.com' }, restart_required: [] })
    await saving
    expect(c.stored.value).toBe('https://example.com')
    expect(c.value.value).toBe('https://newer.example')
  })

  it('revert restores the draft to stored and idles', async () => {
    const c = useSettingCommit<string>({ scope: INSTANCE_SCOPE, key: 'site.title', initial: 'Old', mode: 'text' })
    c.value.value = 'typing'
    c.revert()
    expect(c.value.value).toBe('Old')
    expect(c.state.value).toBe('idle')
  })
})

describe('confirmWhen', () => {
  const opts = () => ({
    scope: INSTANCE_SCOPE, key: 'x', initial: 'required', mode: 'atomic' as const,
    confirmWhen: (next: string, current: string) => next !== 'required' && current === 'required'
      ? { title: 'Weaken?', message: 'm' } : null,
  })
  it('holds the commit and exposes the request; cancel restores without a request', async () => {
    const c = useSettingCommit<string>(opts())
    await c.commit('optional')
    expect(c.pendingConfirm.value?.title).toBe('Weaken?')
    expect(patchInstanceSettings).not.toHaveBeenCalled()
    c.confirmCancel()
    expect(c.pendingConfirm.value).toBeNull()
    expect(c.value.value).toBe('required')
  })
  it('cancel goes back to the stored value that the question found', async () => {
    const c = useSettingCommit<string>({ ...opts(), confirmWhen: () => ({ title: 'Weaken?', stored: 'strict' }) })
    await c.commit('optional')
    expect(c.value.value).toBe('optional')
    c.confirmCancel()
    expect(c.value.value).toBe('strict')
    await c.commit('required')
    expect(c.pendingConfirm.value?.title).toBe('Weaken?')
  })
  it('proceed sends the request', async () => {
    ok()
    const c = useSettingCommit<string>(opts())
    await c.commit('optional')
    await c.confirmProceed()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ x: 'optional' })
    expect(c.stored.value).toBe('optional')
  })
  it('does not fire on the way up', async () => {
    ok()
    const c = useSettingCommit<string>({ ...opts(), initial: 'optional' })
    await c.commit('required')
    expect(c.pendingConfirm.value).toBeNull()
    expect(patchInstanceSettings).toHaveBeenCalled()
  })

  it('can confirm and commit null', async () => {
    ok()
    const c = useSettingCommit<string | null>({
      scope: INSTANCE_SCOPE,
      key: 'x',
      initial: 'override',
      mode: 'atomic',
      confirmWhen: next => next === null ? { title: 'Inherit?', message: 'Use the instance value' } : null,
    })
    await c.commit(null)
    expect(c.pendingConfirm.value?.title).toBe('Inherit?')
    await c.confirmProceed()
    expect(patchInstanceSettings).toHaveBeenCalledWith({ x: null })
    expect(c.stored.value).toBeNull()
  })
})

describe('commitFn override', () => {
  it('uses commitFn instead of the scope PATCH', async () => {
    const commitFn = vi.fn(async () => {})
    const c = useSettingCommit<string>({ scope: INSTANCE_SCOPE, key: 'display_name', initial: 'a', mode: 'text', commitFn })
    await c.commit('b')
    expect(commitFn).toHaveBeenCalledWith('b', false)
    expect(patchInstanceSettings).not.toHaveBeenCalled()
    expect(c.stored.value).toBe('b')
  })
})

describe('the checkbox of a question', () => {
  function asking() {
    const commitFn = vi.fn<(next: string, chosen: boolean) => Promise<void>>().mockResolvedValue(undefined)
    const c = useSettingCommit<string>({
      scope: INSTANCE_SCOPE, key: 'x', initial: 'private', mode: 'atomic', commitFn,
      confirmWhen: () => ({ title: 'Make public?', choice: { label: 'Files too', ticked: 'Open', unticked: 'Closed' } }),
    })
    return { c, commitFn }
  }

  it.each([[true, true], [false, false], [undefined, false]])('passes %s on as %s', async (ticked, chosen) => {
    const { c, commitFn } = asking()
    await c.commit('public')
    await c.confirmProceed(ticked)
    expect(commitFn.mock.calls).toEqual([['public', chosen]])
  })

  it('keeps the choice for Retry after a failed save', async () => {
    const { c, commitFn } = asking()
    commitFn.mockRejectedValueOnce(new Error('offline'))
    await c.commit('public')
    await c.confirmProceed(true)
    expect(c.state.value).toBe('error')
    await c.retry()
    expect(commitFn.mock.calls).toEqual([['public', true], ['public', true]])
    expect(c.stored.value).toBe('public')
  })
})

describe('concurrent request guards', () => {
  it('clear and revert cannot unlock a request in flight', async () => {
    let resolve!: (v: { values: Record<string, unknown>; restart_required: string[] }) => void
    vi.mocked(patchInstanceSettings).mockReturnValueOnce(new Promise(r => { resolve = r }))
    const c = useSettingCommit<boolean>({ scope: INSTANCE_SCOPE, key: 'x', initial: false, mode: 'atomic' })

    const first = c.commit(true)
    c.clear()
    c.revert()
    await c.commit(false)

    expect(c.state.value).toBe('saving')
    expect(c.value.value).toBe(true)
    expect(patchInstanceSettings).toHaveBeenCalledTimes(1)
    resolve({ values: {}, restart_required: [] })
    await first
  })

  it('undo and retry are ignored while a confirm is pending', async () => {
    const confirmWhen = (next: string, current: string) => next !== 'required' && current === 'required'
      ? { title: 'Weaken?', message: 'm' } : null
    const c = useSettingCommit<string>({ scope: INSTANCE_SCOPE, key: 'x', initial: 'required', mode: 'atomic', confirmWhen })
    await c.commit('optional')
    expect(c.pendingConfirm.value?.title).toBe('Weaken?')
    await c.retry()
    await c.undo()
    expect(patchInstanceSettings).not.toHaveBeenCalled()
    c.confirmCancel()
  })

  it('confirmProceed is ignored while a request is in flight', async () => {
    let resolve!: (v: { values: Record<string, unknown>; restart_required: string[] }) => void
    vi.mocked(patchInstanceSettings).mockReturnValueOnce(new Promise(r => { resolve = r }))
    const confirmWhen = (next: string, current: string) => next !== 'required' && current === 'required'
      ? { title: 'Weaken?', message: 'm' } : null
    const c = useSettingCommit<string>({ scope: INSTANCE_SCOPE, key: 'x', initial: 'optional', mode: 'atomic', confirmWhen })
    const first = c.commit('required')
    await c.confirmProceed()
    expect(patchInstanceSettings).toHaveBeenCalledTimes(1)
    resolve({ values: {}, restart_required: [] })
    await first
  })
})

describe('onSuccess error handling', () => {
  it('a throwing onSuccess does not undo a saved value', async () => {
    ok()
    const onSuccess = () => { throw new Error('hook') }
    const c = useSettingCommit<boolean>({ scope: INSTANCE_SCOPE, key: 'media.convert.webp', initial: false, mode: 'atomic', onSuccess })
    await expect(c.commit(true)).rejects.toThrow('hook')
    expect(c.stored.value).toBe(true)
    expect(c.value.value).toBe(true)
    expect(c.state.value).toBe('idle')
    expect(c.error.value).toBe('')
  })
})

describe('a question that needs a read first', () => {
  const question = { title: 'Sure?' }

  function asking() {
    let answer!: (request: typeof question | null) => void
    const confirmWhen = vi.fn(() => new Promise<typeof question | null>(resolve => { answer = resolve }))
    const scope = effectScope()
    const c = scope.run(() => useSettingCommit<boolean>({
      scope: INSTANCE_SCOPE, key: 'crawler.honeypot', initial: false, mode: 'atomic', confirmWhen,
    }))!
    return { c, scope, confirmWhen, answer: (request: typeof question | null) => answer(request) }
  }

  it('ignores a second click during the read', async () => {
    const { c, confirmWhen, answer } = asking()
    const first = c.commit(true)
    expect(c.busy.value).toBe(true)
    await c.commit(true)
    expect(confirmWhen).toHaveBeenCalledOnce()
    answer(question)
    await first
    expect(c.pendingConfirm.value).toEqual(question)
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })

  it('saves nothing when the page is left before a question could be shown', async () => {
    const { c, scope, answer } = asking()
    const first = c.commit(true)
    scope.stop()
    answer(question)
    await first
    expect(patchInstanceSettings).not.toHaveBeenCalled()
  })

  it('still saves a pick that needs no question when the page is left during the read', async () => {
    ok()
    const { c, scope, answer } = asking()
    const first = c.commit(true)
    scope.stop()
    answer(null)
    await first
    expect(patchInstanceSettings).toHaveBeenCalledOnce()
  })
})
