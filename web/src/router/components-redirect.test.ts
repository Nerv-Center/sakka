vi.mock('@/composables/useOperator', () => ({ useOperator: () => ({ isOperator: { value: true }, refreshOperator: async () => {} }) }))
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'

const user = ref({ role: 'admin', default_bundle: 'admin' })
vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ user, ensureLoaded: async () => {}, checkFailure: ref(null), checkFailedOnPage: ref(false) }) }))
vi.mock('@/api/client', async importOriginal => ({
  ...await importOriginal<typeof import('@/api/client')>(),
  getSettings: vi.fn(),
}))
import { getSettings } from '@/api/client'
import { resolveNav } from '@/kanri/shell-nav-map'
import { router } from './index'

// Start each case on another page, so every redirect is a real navigation.
beforeEach(async () => { await router.push('/admin/dashboard') })

describe('instance-level Components URL', () => {
  it.each(['/admin/components', '/components'])(
    "%s opens the default theme's components under Customize > Themes",
    async from => {
      vi.mocked(getSettings).mockResolvedValue({ config: { default_theme: 'broadsheet' } } as never)
      await router.push(from)
      const { path, meta } = router.currentRoute.value
      expect(path).toBe('/admin/themes/broadsheet/components')
      expect(resolveNav(path, meta.atom as string | undefined))
        .toMatchObject({ domain: 'customize', view: 'themes' })
    },
  )
  it('uses vanilla-base when no default theme is set', async () => {
    vi.mocked(getSettings).mockResolvedValue({ config: { default_theme: null } } as never)
    await router.push('/admin/components')
    expect(router.currentRoute.value.path).toBe('/admin/themes/vanilla-base/components')
  })
  it('opens the Themes list when settings fail to load', async () => {
    vi.mocked(getSettings).mockRejectedValue(new Error('offline'))
    await router.push('/admin/components')
    expect(router.currentRoute.value.path).toBe('/admin/themes')
  })
})
