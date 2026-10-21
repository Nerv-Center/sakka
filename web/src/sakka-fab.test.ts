import { afterEach, describe, expect, it, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

// The public-site button script is plain JavaScript served as a static file.
// Each test evaluates it with its own fetch, confirm and alert.
const source = readFileSync(join(dirname(fileURLToPath(import.meta.url)), '../public/sakka-fab.js'), 'utf8')

const admin = { id: 1, username: 'ada', role: 'admin', display_name: null, public_contributions: false }
const user = { ...admin, id: 2, username: 'bob', role: 'user' }

type Reply = { status?: number; body?: unknown } | 'network-error'

/** Answers each `METHOD /path` with its reply; anything unlisted is a 404. */
function serve(routes: Record<string, Reply>) {
  const calls: { method: string; url: string; init: RequestInit }[] = []
  const fetchMock = vi.fn(async (url: string, init: RequestInit = {}) => {
    const method = init.method ?? 'GET'
    calls.push({ method, url, init })
    const reply = routes[`${method} ${url}`]
    if (reply === 'network-error') throw new TypeError('Failed to fetch')
    const status = reply ? (reply.status ?? 200) : 404
    return { ok: status >= 200 && status < 300, status, json: async () => reply?.body ?? {} }
  })
  return { calls, fetchMock }
}

async function run(routes: Record<string, Reply>, { confirmed = true } = {}) {
  const { calls, fetchMock } = serve(routes)
  const confirmMock = vi.fn(() => confirmed)
  const alertMock = vi.fn()
  new Function('fetch', 'confirm', 'alert', source)(fetchMock, confirmMock, alertMock)
  await flushPromises()
  return { calls, confirmMock, alertMock }
}

const button = () => document.querySelector<HTMLAnchorElement>('a[href="/_kanri/"]')

async function rightClick() {
  button()!.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }))
  await flushPromises()
}

afterEach(() => { document.body.innerHTML = '' })

describe('public site new-post button', () => {
  it('asks nothing else when nobody is signed in', async () => {
    const { calls } = await run({ 'GET /api/auth/me': { status: 401, body: { error: 'Authentication required' } } })
    expect(calls.map(c => `${c.method} ${c.url}`)).toEqual(['GET /api/auth/me'])
    expect(button()).toBeNull()
  })

  it('shows to an admin, reading the setting from the user settings endpoint', async () => {
    const { calls } = await run({
      'GET /api/auth/me': { body: admin },
      'GET /api/settings/user': { body: { values: { editor_fab_visible: true } } },
    })
    expect(calls.map(c => `${c.method} ${c.url}`)).toEqual(['GET /api/auth/me', 'GET /api/settings/user'])
    expect(calls[1]!.init.credentials).toBe('include')
    expect(button()).not.toBeNull()
  })

  it('shows when the setting has never been saved', async () => {
    await run({ 'GET /api/auth/me': { body: admin }, 'GET /api/settings/user': { body: { values: {} } } })
    expect(button()).not.toBeNull()
  })

  it('shows when the setting cannot be read', async () => {
    await run({ 'GET /api/auth/me': { body: admin }, 'GET /api/settings/user': { status: 500 } })
    expect(button()).not.toBeNull()
  })

  it.each([['the text', 'false'], ['the boolean the server returns', false]])(
    'stays hidden once the setting is false, as %s', async (_form, saved) => {
      await run({
        'GET /api/auth/me': { body: admin },
        'GET /api/settings/user': { body: { values: { editor_fab_visible: saved } } },
      })
      expect(button()).toBeNull()
    })

  it('does not show to an account that is not an admin', async () => {
    const { calls } = await run({ 'GET /api/auth/me': { body: user } })
    expect(calls.map(c => c.url)).toEqual(['/api/auth/me'])
    expect(button()).toBeNull()
  })

  it('never uses the retired preferences endpoint', async () => {
    const { calls } = await run({
      'GET /api/auth/me': { body: admin },
      'GET /api/settings/user': { body: { values: {} } },
      'PATCH /api/settings/user': { body: { values: {}, restart_required: [] } },
    })
    await rightClick()
    expect(calls.map(c => c.url)).not.toContain('/api/user/preferences')
  })
})

describe('hiding the new-post button with a right-click', () => {
  const shown = {
    'GET /api/auth/me': { body: admin },
    'GET /api/settings/user': { body: { values: {} } },
  }

  it('saves the setting with PATCH and removes the button once that succeeds', async () => {
    const { calls, confirmMock, alertMock } = await run({
      ...shown, 'PATCH /api/settings/user': { body: { values: { editor_fab_visible: false }, restart_required: [] } },
    })
    await rightClick()
    expect(confirmMock).toHaveBeenCalledOnce()
    const patch = calls.find(c => c.method === 'PATCH')!
    expect(patch.url).toBe('/api/settings/user')
    expect(patch.init.credentials).toBe('include')
    expect(patch.init.headers).toEqual({ 'Content-Type': 'application/json' })
    expect(JSON.parse(patch.init.body as string)).toEqual({ editor_fab_visible: 'false' })
    expect(button()).toBeNull()
    expect(alertMock).not.toHaveBeenCalled()
  })

  it.each([
    ['rejects the request', { status: 500, body: { error: 'HTTP 500' } }],
    ['no longer recognises the session', { status: 401, body: { error: 'Authentication required' } }],
    ['cannot be reached', 'network-error' as const],
  ])('keeps the button and alerts when the server %s', async (_case, reply) => {
    const { alertMock } = await run({ ...shown, 'PATCH /api/settings/user': reply })
    await rightClick()
    expect(button()).not.toBeNull()
    expect(alertMock).toHaveBeenCalledWith('Failed to save preference. Try again in a moment.')
  })

  it('saves nothing when the question is declined', async () => {
    const { calls } = await run(shown, { confirmed: false })
    await rightClick()
    expect(calls.some(c => c.method === 'PATCH')).toBe(false)
    expect(button()).not.toBeNull()
  })
})
