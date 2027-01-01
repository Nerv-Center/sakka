import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { effectScope, nextTick } from 'vue'
import { apiFetch, nameAppUser, requestResponse } from '@/api/http-request'
import { useAuth } from './useAuth'
import { useOtherUser, usePageReadOnly, watchForOtherUser } from './useOtherUser'

vi.mock('../router', () => ({ router: { push: vi.fn() } }))

const person = (id: number, username: string, display_name: string | null = null) =>
  ({ id, username, role: 'admin', display_name, default_bundle: null, public_contributions: false })
const erik = person(1, 'erik', 'Erik Sund'), nora = person(2, 'nora', 'Nora Lind'), sam = person(3, 'sam')

/** The browser's session: whose cookie every request carries. The server refuses a request that names anyone else. */
let session: ReturnType<typeof person> | null | 'down' = erik
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status })
const server = vi.fn(async (path: string, init: RequestInit = {}) => {
  if (session === 'down') return json({ error: 'Unavailable' }, 503)
  if (!session) return json({ error: 'Unauthorized' }, 401)
  const named = new Headers(init.headers).get('X-Sakka-Expected-User')
  if (named !== null && named !== String(session.id)) return json({ error: 'A different user is signed in.', code: 'user_changed' }, 401)
  return json(path === '/api/auth/me' ? session : {})
})

const page = useOtherUser()
const load = () => requestResponse('/spaces').catch(() => {})
const send = (method: string) => requestResponse('/settings', { method, body: '{}' }).catch(() => {})
const focus = () => { window.dispatchEvent(new Event('focus')) }
const settled = () => new Promise(resolve => setTimeout(resolve, 0))
const typeText = () => { document.body.innerHTML = '<input value="Garden club">'; document.querySelector('input')!.dispatchEvent(new Event('input', { bubbles: true })) }
const loads = () => server.mock.calls.filter(([path]) => path === '/api/auth/me').length
const routerPush = async () => vi.mocked((await import('../router')).router.push)

let stop: () => void
beforeEach(async () => {
  session = erik
  server.mockClear()
  vi.stubGlobal('fetch', server)
  await useAuth().loadUser()
  stop = watchForOtherUser()
})
afterEach(async () => {
  stop(); nameAppUser(null); document.body.innerHTML = ''
  ;(await routerPush()).mockClear()
  vi.unstubAllGlobals(); vi.restoreAllMocks()
})

describe('the window', () => {
  it('opens after a refused load and names who is signed in now', async () => {
    session = nora
    await load(); await settled()
    expect(page.blocked.value).toBe(true)
    expect(page.windowOpen.value).toBe(true)
    expect(page.signedInNow.value).toEqual({ id: '2', name: 'Nora Lind', username: 'nora' })
    expect(page.changesNotSaved.value).toBe(false)
    expect(await routerPush()).not.toHaveBeenCalled()
  })

  it('asks who is signed in once for a page whose loads are all refused', async () => {
    session = nora
    const before = loads()
    await Promise.all([load(), load(), load(), load()]); await settled()
    expect(loads()).toBe(before + 1)
  })

  it('stays away when the same user is signed in again by the time it asks', async () => {
    session = nora
    const refusal = load()
    session = erik
    const before = page.reloads.value
    await refusal; await settled()
    expect(loads()).toBe(2)
    expect(page.reloads.value).toBe(before)
    expect(page.blocked.value).toBe(false)
    expect(page.windowOpen.value).toBe(false)
  })

  it('opens without a name when the lookup fails, and shows the name once it is known', async () => {
    session = nora
    server.mockImplementationOnce(server.getMockImplementation()!).mockImplementationOnce(async () => json({}, 503))
    await load(); await settled()
    expect(page.windowOpen.value).toBe(true)
    expect(page.signedInNow.value).toBe('unknown')
    focus(); await settled()
    expect(page.signedInNow.value).toMatchObject({ username: 'nora' })
  })

  it('keeps the name it knows when a later lookup fails', async () => {
    session = nora
    await load(); await settled()
    session = 'down'
    focus(); await settled()
    expect(page.signedInNow.value).toMatchObject({ username: 'nora' })
  })

  it('follows a third user, and a sign-out, when the tab gets the focus', async () => {
    session = nora
    await load(); await settled()
    session = sam
    focus(); await settled()
    expect(page.signedInNow.value).toEqual({ id: '3', name: 'sam', username: 'sam' })
    session = null
    focus(); await settled()
    expect(page.signedInNow.value).toBe('nobody')
    expect(page.blocked.value).toBe(true)
    expect(await routerPush()).not.toHaveBeenCalled()
  })

  it('closes and lets the page work again once its user is back', async () => {
    session = nora
    await load(); await settled()
    session = erik
    focus(); await settled()
    expect(page.blocked.value).toBe(false)
    expect(page.windowOpen.value).toBe(false)
    await expect(requestResponse('/settings', { method: 'PUT' })).resolves.toMatchObject({ status: 200 })
  })

  it('asks nothing on focus while nothing was refused', async () => {
    const before = loads()
    focus(); await settled()
    expect(loads()).toBe(before)
  })
})

describe('after Close', () => {
  beforeEach(async () => {
    session = nora
    await load(); await settled()
    page.closeWindow()
  })

  it('a load in the background does not open it again', async () => {
    await load(); await settled()
    expect(page.windowOpen.value).toBe(false)
    expect(page.blocked.value).toBe(true)
  })

  it.each(['PUT', 'PATCH', 'POST', 'DELETE'])('a refused %s opens it again', async method => {
    await send(method); await settled()
    expect(page.windowOpen.value).toBe(true)
  })

  it.each(['/preview/html', '/spaces/example/home/preview', '/addon-preview', '/auth/lsp-ticket'])('%s, which the page sends by itself, does not open it again', async path => {
    await requestResponse(path, { method: 'POST', body: '{}' }).catch(() => {}); await settled()
    expect(page.windowOpen.value).toBe(false)
  })

  it('opening another page opens it again', async () => {
    page.pageOpened(); await settled()
    expect(page.windowOpen.value).toBe(true)
  })

  it('a tab that gets the focus does not open it again', async () => {
    focus(); await settled()
    expect(page.windowOpen.value).toBe(false)
  })
})

describe('"Changes on this page are not saved."', () => {
  beforeEach(() => { session = nora })

  it.each([['PUT', true], ['PATCH', true], ['DELETE', true], ['POST', false]])('a refused %s with nothing typed: %s', async (method, shown) => {
    await send(method); await settled()
    expect(page.changesNotSaved.value).toBe(shown)
  })

  it('shows for typed text', async () => {
    typeText()
    await load(); await settled()
    expect(page.changesNotSaved.value).toBe(true)
  })

  it('does not show for text typed on the page before', async () => {
    typeText(); page.pageOpened()
    await load(); await settled()
    expect(page.changesNotSaved.value).toBe(false)
  })

  it('does not show for typed text that was saved', async () => {
    session = erik
    typeText()
    await requestResponse('/settings', { method: 'PUT', body: '{"name":"Garden club"}' })
    session = nora
    await load(); await settled()
    expect(page.changesNotSaved.value).toBe(false)
  })

  it('shows for typed text after something else was saved', async () => {
    session = erik
    typeText()
    await send('PATCH')
    await requestResponse('/preview', { method: 'POST', body: '{"name":"Garden club"}' })
    session = nora
    await load(); await settled()
    expect(page.changesNotSaved.value).toBe(true)
  })

  it('goes when another page opens behind the window', async () => {
    typeText()
    await load(); await settled()
    page.pageOpened()
    expect(page.changesNotSaved.value).toBe(false)
  })

  it('appears when a change is refused while the window is open', async () => {
    await load(); await settled()
    expect(page.changesNotSaved.value).toBe(false)
    await send('PUT')
    expect(page.changesNotSaved.value).toBe(true)
  })
})

describe('once the user is back', () => {
  const back = async () => { session = erik; focus(); await settled() }
  beforeEach(() => { session = nora })

  it('a page whose loads were refused loads again', async () => {
    const before = page.reloads.value
    await load(); await settled(); await back()
    expect(page.reloads.value).toBe(before + 1)
  })

  it.each([
    ['typed text', async () => { typeText(); await load() }],
    ['a change that was refused', async () => { await send('PUT'); await load() }],
    ['its data', async () => { await send('POST') }],
  ])('a page with %s stays as it is', async (_name, happen) => {
    const before = page.reloads.value
    await happen(); await settled(); await back()
    expect(page.blocked.value).toBe(false)
    expect(page.reloads.value).toBe(before)
  })
})

describe('the buttons', () => {
  beforeEach(() => { session = nora })

  it('Sign in opens the sign-in page in another tab', () => {
    const open = vi.spyOn(window, 'open').mockReturnValue(null)
    page.signIn()
    expect(open).toHaveBeenCalledWith(expect.stringMatching(/login$/), '_blank', 'noopener')
  })

  it.each([['asks nothing more once the window said that changes are lost', true], ['leaves the question to the page otherwise', false]])('Continue as %s', async (_name, typed) => {
    const asked = vi.fn(), reload = vi.fn(() => { window.dispatchEvent(new Event('beforeunload')) })
    vi.stubGlobal('location', { ...window.location, reload })
    window.addEventListener('beforeunload', asked)
    try {
      if (typed) typeText()
      await load(); await settled()
      page.continueAsSignedIn()
      expect(reload).toHaveBeenCalledOnce()
      expect(asked).toHaveBeenCalledTimes(typed ? 0 : 1)
    } finally { window.removeEventListener('beforeunload', asked) }
  })
})

it('signing out in the old tab leaves the other user signed in and opens the window', async () => {
  session = nora
  const loggedOut = vi.fn()
  window.addEventListener('sakka:logout', loggedOut)
  try {
    await useAuth().logout(); await settled()
    expect(page.windowOpen.value).toBe(true)
    expect(loggedOut).not.toHaveBeenCalled()
    expect(useAuth().user.value?.username).toBe('erik')
    expect(await routerPush()).not.toHaveBeenCalled()
  } finally { window.removeEventListener('sakka:logout', loggedOut) }
})

it('signing out once nobody is signed in leaves no window on the sign-in page', async () => {
  session = nora
  await load(); await settled()
  page.closeWindow()
  session = null
  await useAuth().logout(); page.pageOpened(); await settled()
  expect(page.blocked.value).toBe(false)
  expect(page.windowOpen.value).toBe(false)
})

it('the page can be used until the window opens', async () => {
  let answer!: (response: Response) => void
  session = nora
  server.mockImplementationOnce(server.getMockImplementation()!).mockImplementationOnce(() => new Promise(resolve => { answer = resolve }))
  await load()
  expect(page.blocked.value).toBe(true)
  expect(page.windowClosed.value).toBe(false)
  answer(json(nora)); await settled()
  expect(page.windowOpen.value).toBe(true)
  page.closeWindow()
  expect(page.windowClosed.value).toBe(true)
})

it('an ended session still opens the sign-in page', async () => {
  session = null
  await load(); await settled()
  expect(page.blocked.value).toBe(false)
  expect(await routerPush()).toHaveBeenCalledWith('/login')
})

it('an upload in the old tab is refused and opens the window', async () => {
  session = nora
  await expect(apiFetch('/media', { method: 'POST', body: new FormData() })).rejects.toMatchObject({ code: 'user_changed' })
  await settled()
  expect(page.windowOpen.value).toBe(true)
})

it('a check that fails keeps the name that requests carry, and its user can come back', async () => {
  session = 'down'
  await useAuth().loadUser()
  expect(useAuth().user.value).toBeNull()
  session = nora
  await load(); await settled()
  expect(page.windowOpen.value).toBe(true)
  session = erik
  focus(); await settled()
  expect(page.blocked.value).toBe(false)
})

describe('the page is read-only', () => {
  const modal = (open: boolean) => {
    const dialog = document.createElement('dialog')
    dialog.toggleAttribute('open', open)
    // jsdom has no top layer, so it never matches :modal.
    dialog.matches = selector => selector === ':modal'
    return document.body.appendChild(dialog)
  }

  it('after Close, until its user is back', async () => {
    const scope = effectScope(), readOnly = scope.run(usePageReadOnly)!
    session = nora
    await load(); await settled()
    expect(readOnly.value).toBe(false)
    page.closeWindow(); await nextTick()
    expect(readOnly.value).toBe(true)
    session = erik; focus(); await settled(); await nextTick()
    expect(readOnly.value).toBe(false)
    scope.stop()
  })

  it('but not while a dialog of the page is open', async () => {
    const scope = effectScope(), readOnly = scope.run(usePageReadOnly)!
    const dialog = modal(true)
    session = nora
    await load(); await settled()
    page.closeWindow(); await nextTick()
    expect(readOnly.value).toBe(false)
    dialog.remove(); await settled()
    expect(readOnly.value).toBe(true)
    const next = modal(false); next.toggleAttribute('open', true); await settled()
    expect(readOnly.value).toBe(false)
    scope.stop()
  })
})
