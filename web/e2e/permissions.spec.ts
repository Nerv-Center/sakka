import { test, expect } from '@playwright/test'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

// The E2E scaffold always has an "example" space.
const SPACE_SLUG = 'example'

test.describe('Space Permissions', () => {
  // Create a secondary user once for all workflow tests, clean up after.
  let testUserId = -1
  const testUsername = `e2e_perm_${Date.now()}`

  test.beforeAll(async ({ request }) => {
    const email = `perm-test-${Date.now()}@example.com`
    const createInvRes = await request.post(`${API}/admin/invitations`, {
      data: { email, role: 'author' },
    })
    if (!createInvRes.ok()) throw new Error('Failed to create invitation for permission test user')
    const { token } = await createInvRes.json() as { token: string }

    const registerRes = await request.post(`${API}/auth/register`, {
      data: { username: testUsername, password: 'test_password_123', invitation_token: token },
    })
    if (!registerRes.ok()) throw new Error('Failed to register permission test user')
    const { user } = await registerRes.json() as { user: { id: number } }
    testUserId = user.id
  })

  test.afterAll(async ({ request }) => {
    if (testUserId !== -1) {
      await request.delete(`${API}/admin/users/${testUserId}`).catch(() => {})
    }
    // Ensure no lingering permission
    await request.delete(`${API}/admin/spaces/${SPACE_SLUG}/permissions/${testUserId}`).catch(() => {})
  })

  test('space editor shows permissions section', async ({ page }) => { // smoke test
    await page.goto('/_kanri/spaces')
    const spaceLink = page.locator('a[href*="/spaces/"]').first()
    if (await spaceLink.isVisible()) {
      await spaceLink.click()
      await expect(page.getByText('Permissions')).toBeVisible()
      await expect(page.getByText(/grant specific users/i)).toBeVisible()
    }
  })

  test('permissions section shows user dropdown and role selector', async ({ page }) => { // smoke test
    await page.goto('/_kanri/spaces')
    const spaceLink = page.locator('a[href*="/spaces/"]').first()
    if (await spaceLink.isVisible()) {
      await spaceLink.click()
      await expect(page.getByText('Permissions')).toBeVisible()
      // User dropdown and role selector should be present
      await expect(page.getByText('Select user...')).toBeVisible()
      await expect(page.getByRole('button', { name: 'Grant' })).toBeVisible()
    }
  })

  test('permissions shows empty state when no explicit permissions', async ({ page }) => { // smoke test
    await page.goto('/_kanri/spaces')
    const spaceLink = page.locator('a[href*="/spaces/"]').first()
    if (await spaceLink.isVisible()) {
      await spaceLink.click()
      await expect(page.getByText(/no explicit permissions/i)).toBeVisible({ timeout: 5_000 })
    }
  })

  test('grant button disabled when no user selected', async ({ page }) => { // smoke test
    await page.goto('/_kanri/spaces')
    const spaceLink = page.locator('a[href*="/spaces/"]').first()
    if (await spaceLink.isVisible()) {
      await spaceLink.click()
      const grantBtn = page.getByRole('button', { name: 'Grant' })
      await expect(grantBtn).toBeDisabled()
    }
  })

  test('grant and revoke permission with API verification', async ({ page, request }) => {
    expect(testUserId).toBeGreaterThan(0)

    // Navigate to the example space editor
    await page.goto(`/_kanri/spaces/${SPACE_SLUG}`)
    await expect(page.getByText('Permissions')).toBeVisible({ timeout: 5_000 })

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
    const listRes = await request.get(`${API}/admin/spaces/${SPACE_SLUG}/permissions`)
    expect(listRes.ok()).toBeTruthy()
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
    const listAfterRes = await request.get(`${API}/admin/spaces/${SPACE_SLUG}/permissions`)
    expect(listAfterRes.ok()).toBeTruthy()
    const permsAfter = await listAfterRes.json() as Array<{ user_id: number }>
    expect(permsAfter.find(p => p.user_id === testUserId)).toBeUndefined()
  })
})
