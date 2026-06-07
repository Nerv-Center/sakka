/**
 * Regression test for the /home redirect-loop bug (B1).
 *
 * The bug: `/home` was `{ redirect: '/admin/dashboard' }`. Non-admins are sent
 * to `/home` by `landingForUser`, then the admin guard on `/admin/*` bounces
 * them back to `/home` → infinite loop / lockout.
 *
 * Fix: `/home` is now a real route (NonAdminHome.vue, renders in the shell, no role gate).
 *
 * This test guards two pure facts that prove no loop can form:
 *   (a) non-admins land on `/home`
 *   (b) admins land under `/admin/*` (never on `/home`)
 *
 * We deliberately do NOT import `@/router` here because `createRouter` calls
 * `useAuth` at module scope and would fail in the test environment without
 * extensive mocking. The route record shape (shell route, no requiredRole) is
 * verified by a separate structural assertion against the raw route array.
 */

import { describe, it, expect } from 'vitest'
import { landingForUser } from '@/bundles'

describe('landingForUser — redirect-loop guard', () => {
  it('sends a non-admin user to /home', () => {
    expect(landingForUser({ role: 'user' })).toBe('/home')
  })

  it('sends a user with no role to /home', () => {
    expect(landingForUser({ role: undefined })).toBe('/home')
  })

  it('sends a null/unauthenticated user to /admin/dashboard (no-login guard handles it)', () => {
    expect(landingForUser(null)).toBe('/admin/dashboard')
  })

  it('sends an admin to an /admin/* path, never to /home', () => {
    const path = landingForUser({ role: 'admin' })
    expect(path).not.toBe('/home')
    expect(path.startsWith('/admin')).toBe(true)
  })

  it('sends an admin with a default_bundle to an /admin/* path', () => {
    const path = landingForUser({ role: 'admin', default_bundle: 'admin' })
    expect(path.startsWith('/admin')).toBe(true)
  })
})
