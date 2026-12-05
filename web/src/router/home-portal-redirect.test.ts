vi.mock('@/composables/useOperator', () => ({ useOperator: () => ({ isOperator: { value: true }, refreshOperator: async () => {} }) }))
import { beforeEach, expect, it, vi } from 'vitest'
import { ref } from 'vue'

const user = ref({ role: 'admin', default_bundle: 'admin' })
vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ user, ensureLoaded: async () => {} }) }))
import { router } from './index'

beforeEach(async () => { await router.push('/admin/dashboard') })

it.each(['/admin/themes/broadsheet/portal', '/home-sections'])('%s opens the home Portal', async from => {
  await router.push(from)
  expect(router.currentRoute.value.path).toBe('/admin/portal')
})
