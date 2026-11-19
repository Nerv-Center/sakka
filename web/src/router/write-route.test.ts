vi.mock('@/composables/useOperator', () => ({ useOperator: () => ({ isOperator: { value: true }, refreshOperator: async () => {} }) }))
vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ user: { value: null }, ensureLoaded: async () => {} }) }))
import { expect, it, vi } from 'vitest'
import { router } from './index'

it.each(['/write', '/write/blog/journal', '/write/blog/journal/a-story'])('%s stays open when a request finds the session ended', path => {
  // Without it a 401 sends the author to sign-in, and the post page never shows its own signed-out state.
  expect(router.resolve(path).meta.keepPageWhenSignedOut).toBe(true)
})
