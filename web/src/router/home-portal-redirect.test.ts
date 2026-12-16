vi.mock('@/composables/useOperator', () => ({ useOperator: () => ({ isOperator: { value: true }, refreshOperator: async () => {} }) }))
import { beforeEach, expect, it, vi } from 'vitest'
import { ref } from 'vue'

const user = ref({ role: 'admin', default_bundle: 'admin' })
vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ user, ensureLoaded: async () => {}, checkFailure: ref(null), checkFailedOnPage: ref(false) }) }))
// The redirect is under test, not the page: loading the real one compiles the
// whole document editor and takes longer than the test timeout.
vi.mock('@/pages/HomePortalPage.vue', () => ({ default: { render: () => null } }))
import { router } from './index'

beforeEach(async () => { await router.push('/admin/dashboard') })

it.each(['/admin/themes/broadsheet/portal', '/home-sections'])('%s opens the home Portal', async from => {
  await router.push(from)
  expect(router.currentRoute.value.path).toBe('/admin/portal')
})
