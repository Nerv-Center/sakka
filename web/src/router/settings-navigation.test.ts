import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import { loadRouteLocation } from 'vue-router'

const user = ref({ role: 'admin', default_bundle: 'admin' })
vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ user, ensureLoaded: async () => {}, checkFailure: ref(null), checkFailedOnPage: ref(false) }) }))
import { router } from './index'

const relocations: [string, string][] = [
  ['/admin/settings#site.title', '/admin/settings/identity#site.title'],
  ['/admin/settings/site#site.locale', '/admin/settings/identity#site.locale'],
  ['/admin/settings/preferences#site.date_format', '/admin/settings/identity#site.date_format'],
  ['/admin/settings/editor#site.default_theme', '/admin/settings/appearance#site.default_theme'],
  ['/s/example/settings#cover', '/s/example/customize#cover'],
]

// A navigation finishes only after the router has loaded the lazy view of the
// route it lands on. The first load of a view imports its whole module graph,
// several seconds for SpaceView on a busy machine, and that time counted
// against the 5 s timeout of whichever test got there first. Load the views of
// every route these tests land on while the file is collected instead.
await Promise.all([...relocations.map(([, to]) => to), '/home', '/s/example', '/s/example/settings']
  .map(path => loadRouteLocation(router.resolve(path))))

beforeEach(() => { user.value.role = 'admin' })
describe('settings links through the real router', () => {
  it.each(relocations)('preserves and relocates %s', async (from, to) => {
    await router.push(from)
    expect(router.currentRoute.value.fullPath).toBe(to)
  })
  it('retains the instance-admin gate on direct settings children', async () => {
    user.value.role = 'user'
    await router.push('/admin/settings/space-permissions')
    expect(router.currentRoute.value.path).toBe('/home')
  })
})

describe('space links through the real router', () => {
  it('lands the old /spaces/<space> link on the space home', async () => {
    await router.push('/spaces/example')
    expect(router.currentRoute.value.fullPath).toBe('/s/example')
    expect(router.currentRoute.value.name).toBe('space-view')
  })
  it('keeps sending /spaces/<space>/manage to the space settings', async () => {
    await router.push('/spaces/example/manage')
    expect(router.currentRoute.value.fullPath).toBe('/s/example/settings')
  })
})
