import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

// Startup ordering does not depend on styles or generated UnoCSS.
vi.mock('./base.css', () => ({}))
vi.mock('./styles/admin-tokens.css', () => ({}))
vi.mock('virtual:uno.css', () => ({}))

let events: string[]
let finishRouting: () => void
let routingReady: Promise<void>
const originalUrl = window.location.href

async function completeStartup() {
  finishRouting()
  await vi.dynamicImportSettled()
  await routingReady
}

beforeEach(() => {
  vi.resetModules()
  const startupEvents: string[] = []
  events = startupEvents
  const ready = new Promise<void>(resolve => { finishRouting = resolve })
  routingReady = ready
  const router = { isReady: () => { startupEvents.push('ready'); return ready } }
  const i18n = {}
  const moodWeb = {}
  const app = {
    use(plugin: unknown) {
      startupEvents.push(plugin === router ? 'use:router' : plugin === moodWeb ? 'use:mood-web' : 'use:i18n')
      return app
    },
    mount(selector: string) { startupEvents.push(`mount:${selector}`) },
  }
  vi.doMock('vue', () => ({ createApp: () => { startupEvents.push('create'); return app } }))
  vi.doMock('mood-web/vue', () => ({ MoodWeb: moodWeb }))
  vi.doMock('./App.vue', () => ({ default: {} }))
  vi.doMock('./router', () => {
    startupEvents.push(`router:${window.location.pathname}${window.location.search}`)
    return { router }
  })
  vi.doMock('./i18n', () => ({ default: i18n }))
  vi.doMock('./composables/useAdminTheme', () => ({
    useAdminTheme: () => startupEvents.push('theme'),
    syncAdminThemeFromApi: () => startupEvents.push('sync:admin'),
  }))
  vi.doMock('./composables/useEditorTheme', () => ({
    syncEditorThemeFromApi: () => startupEvents.push('sync:editor'),
  }))
})

afterEach(async () => {
  // Complete even a failed assertion's startup before resetting mocks or URL.
  await completeStartup()
  window.history.replaceState(null, '', originalUrl)
  vi.resetModules()
})

describe('application startup', () => {
  it('rewrites a public invitation before initializing router history', async () => {
    window.history.replaceState(null, '', '/invite/token?source=email')
    await import('./main')
    await vi.dynamicImportSettled()
    expect(events).toContain('ready')
    expect(events).toContain('router:/_kanri/invite/token?source=email')
    expect(window.location.pathname).toBe('/_kanri/invite/token')
    expect(events).not.toContain('mount:#app')
    finishRouting()
    await routingReady
    expect(events).toContain('mount:#app')
  })

  it('installs plugins and local theme before readiness, then mounts before syncing preferences', async () => {
    window.history.replaceState(null, '', '/_kanri/write/alpha/blog/post')
    await import('./main')
    await vi.dynamicImportSettled()
    expect(events.filter(event => !event.startsWith('router:'))).toEqual([
      'create', 'use:mood-web', 'use:router', 'use:i18n', 'theme', 'ready',
    ])
    expect(events).toContain('router:/_kanri/write/alpha/blog/post')
    finishRouting()
    await routingReady
    expect(events.slice(-3)).toEqual(['mount:#app', 'sync:admin', 'sync:editor'])
  })

  it('finishes a delayed router import before releasing startup state', async () => {
    const startupEvents = events
    const ready = routingReady
    let releaseRouterImport!: () => void
    let markRouterImportStarted!: () => void
    const routerImport = new Promise<void>(resolve => { releaseRouterImport = resolve })
    const routerImportStarted = new Promise<void>(resolve => { markRouterImportStarted = resolve })
    vi.doMock('./router', async () => {
      markRouterImportStarted()
      await routerImport
      return { router: { isReady: () => ready } }
    })

    await import('./main')
    await routerImportStarted
    let completed = false
    const completion = completeStartup().then(() => { completed = true })
    try {
      await Promise.resolve()
      expect(completed).toBe(false)
      expect(startupEvents).not.toContain('mount:#app')
    } finally {
      releaseRouterImport()
      await completion
    }
    expect(startupEvents.slice(-3)).toEqual(['mount:#app', 'sync:admin', 'sync:editor'])
  })
})
