import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'

const user = ref({ role: 'admin', default_bundle: 'admin' })
vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ user, ensureLoaded: async () => {} }) }))
import { router } from './index'

beforeEach(() => { user.value.role = 'admin' })
describe('settings links through the real router', () => {
  it.each([
    ['/admin/settings#site.title', '/admin/settings/identity#site.title'],
    ['/admin/settings/site#site.locale', '/admin/settings/identity#site.locale'],
    ['/admin/settings/preferences#site.date_format', '/admin/settings/identity#site.date_format'],
    ['/admin/settings/editor#site.default_theme', '/admin/settings/appearance#site.default_theme'],
    ['/s/example/settings#cover', '/s/example/customize#cover'],
  ])('preserves and relocates %s', async (from, to) => {
    await router.push(from)
    expect(router.currentRoute.value.fullPath).toBe(to)
  })
  it('retains the instance-admin gate on direct settings children', async () => {
    user.value.role = 'user'
    await router.push('/admin/settings/space-permissions')
    expect(router.currentRoute.value.path).toBe('/home')
  })
})
