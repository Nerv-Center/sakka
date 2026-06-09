import { test, expect } from './fixtures'
import { apiBase, apiFetch } from './_helpers'

// The E2E scaffold always has an "example" space. Permissions + categories for a
// space are managed on the instance-admin space console at /admin/spaces/:slug
// (the SpaceEditorPage), which is admin-gated — the storageState session is the
// bootstrap admin, so it loads.
const SPACE_SLUG = 'example'

test.describe('Space Permissions', () => {
  // Create a secondary user once for all workflow tests, clean up after.
  let testUserId = -1
  // Unique across parallel workers sharing the one server/DB.
  const testUsername = `e2e_perm_${Date.now()}_${process.pid}`

  test.beforeAll(async () => {
    // Instance invitations carry a SYSTEM role (admin|user) — `author` is a
    // per-space role and is rejected here (400). Register the user as `user`,
    // then grant the per-space role through the space console below.
    const email = `perm-test-${Date.now()}_${process.pid}@example.com`
    const createInvRes = await apiFetch('/admin/invitations', {
      method: 'POST',
      body: JSON.stringify({ email, role: 'user' }),
    })
    if (!createInvRes.ok) throw new Error(`Failed to create invitation: ${createInvRes.status} ${await createInvRes.text()}`)
    const { token } = await createInvRes.json() as { token: string }

    const registerRes = await fetch(`${apiBase()}/auth/register`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ username: testUsername, password: 'test_password_123', invitation_token: token }),
    })
    if (!registerRes.ok) throw new Error(`Failed to register permission test user: ${registerRes.status} ${await registerRes.text()}`)
    const { user } = await registerRes.json() as { user: { id: number } }
    testUserId = user.id
  })

  test.afterAll(async () => {
    await apiFetch(`/admin/spaces/${SPACE_SLUG}/permissions/${testUserId}`, { method: 'DELETE' }).catch(() => {})
    if (testUserId !== -1) {
      await apiFetch(`/admin/users/${testUserId}`, { method: 'DELETE' }).catch(() => {})
    }
  })

  test('grant and revoke permission with API verification', async ({ page }) => {
    expect(testUserId).toBeGreaterThan(0)

    // Navigate to the example space console (instance-admin infra/lifecycle page).
    await page.goto(`/_kanri/admin/spaces/${SPACE_SLUG}`)
    await expect(page.getByRole('heading', { name: 'Permissions' })).toBeVisible({ timeout: 5_000 })

    // The Permissions section has a "Select user..." placeholder option — use that
    // to find the user dropdown, which is unique on the page.
    const userDropdown = page.locator('select').filter({ hasText: 'Select user...' })
    await expect(userDropdown).toBeVisible()
    await userDropdown.selectOption({ value: String(testUserId) })

    // The role dropdown immediately follows the user dropdown in the grant form.
    // Select "editor" role.
    const grantForm = page.locator('.flex.gap-2').filter({ has: page.getByRole('button', { name: 'Grant' }) })
    const roleDropdown = grantForm.locator('select').nth(1)
    await roleDropdown.selectOption('editor')

    // Click Grant
    await page.getByRole('button', { name: 'Grant' }).click()

    // Verify the permission entry appears in the permissions list
    await expect(page.getByText(testUsername)).toBeVisible({ timeout: 5_000 })

    // Verify via API
    const listRes = await apiFetch(`/admin/spaces/${SPACE_SLUG}/permissions`)
    expect(listRes.ok).toBeTruthy()
    const perms = await listRes.json() as Array<{ user_id: number; role: string }>
    const granted = perms.find(p => p.user_id === testUserId)
    expect(granted).toBeDefined()
    expect(granted!.role).toBe('editor')

    // Revoke the permission. The Revoke button uses opacity-0 group-hover:opacity-100,
    // so hover over the permission row to make it visible, then click.
    const permRow = page.locator('.group').filter({ hasText: testUsername })
    await permRow.hover()
    await permRow.getByText('Revoke').click()

    // Verify the permission entry is gone from the UI
    await expect(page.getByText(testUsername)).not.toBeVisible({ timeout: 5_000 })

    // Verify via API that permissions list no longer contains this user
    const listAfterRes = await apiFetch(`/admin/spaces/${SPACE_SLUG}/permissions`)
    expect(listAfterRes.ok).toBeTruthy()
    const permsAfter = await listAfterRes.json() as Array<{ user_id: number }>
    expect(permsAfter.find(p => p.user_id === testUserId)).toBeUndefined()
  })
})
