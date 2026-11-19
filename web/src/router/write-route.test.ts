vi.mock('@/composables/useOperator', () => ({ useOperator: () => ({ isOperator: { value: true }, refreshOperator: async () => {} }) }))
vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ user: { value: null }, ensureLoaded: async () => {} }) }))
import { expect, it, vi } from 'vitest'
import { router } from './index'

it.each(['/write', '/write/blog/journal', '/write/blog/journal/a-story', '/write/notes/ideas/first'])('%s leaves keeping the page open after a 401 to the page shown', path => {
  // The post page keeps itself open while it is shown; the Typst editor on the same route sends the author to sign in.
  expect(router.resolve(path).meta).not.toHaveProperty('keepPageWhenSignedOut')
})
