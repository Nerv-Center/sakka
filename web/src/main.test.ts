import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

let events: string[]
let finishRouting: () => void
const originalUrl = window.location.href

beforeEach(() => {
  vi.resetModules()
  events = []
  const ready = new Promise<void>(resolve => { finishRouting = resolve })
  const router = { isReady: () => { events.push('ready'); return ready } }
  const i18n = {}
  const app = {
    use(plugin: unknown) { events.push(plugin === router ? 'use:router' : 'use:i18n'); return app },
    mount(selector: string) { events.push(`mount:${selector}`) },
  }
  vi.doMock('vue', () => ({ createApp: () => { events.push('create'); return app } }))
  vi.doMock('./App.vue', () => ({ default: {} }))
  vi.doMock('./router', () => {
    events.push(`router:${window.location.pathname}${window.location.search}`)
    return { router }
  })
  vi.doMock('./i18n', () => ({ default: i18n }))
  vi.doMock('./composables/useAdminTheme', () => ({
    useAdminTheme: () => events.push('theme'),
    syncAdminThemeFromApi: () => events.push('sync:admin'),
  }))
  vi.doMock('./composables/useEditorTheme', () => ({
    syncEditorThemeFromApi: () => events.push('sync:editor'),
  }))
})

afterEach(() => {
  window.history.replaceState(null, '', originalUrl)
  vi.resetModules()
})

describe('application startup', () => {
  it('rewrites a public invitation before initializing router history', async () => {
    window.history.replaceState(null, '', '/invite/token?source=email')
    await import('./main')
    await vi.waitFor(() => expect(events).toContain('ready'))
    expect(events).toContain('router:/_kanri/invite/token?source=email')
    expect(window.location.pathname).toBe('/_kanri/invite/token')
    finishRouting()
    await vi.waitFor(() => expect(events).toContain('mount:#app'))
  })

  it('installs plugins and local theme before readiness, then mounts before syncing preferences', async () => {
    window.history.replaceState(null, '', '/_kanri/write/alpha/blog/post')
    await import('./main')
    await vi.waitFor(() => expect(events).toContain('ready'))
    expect(events.filter(event => !event.startsWith('router:'))).toEqual([
      'create', 'use:router', 'use:i18n', 'theme', 'ready',
    ])
    expect(events).toContain('router:/_kanri/write/alpha/blog/post')
    finishRouting()
    await vi.waitFor(() => expect(events).toContain('sync:editor'))
    expect(events.slice(-3)).toEqual(['mount:#app', 'sync:admin', 'sync:editor'])
  })
})
