import { test, expect } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'

const __filename = fileURLToPath(import.meta.url)
const __dirname = dirname(__filename)

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

// The E2E scaffold always has an "example" space.
const SPACE_SLUG = 'example'

function adminToken(): string {
  const state = JSON.parse(
    readFileSync(join(__dirname, '.auth', 'state.json'), 'utf-8'),
  )
  const origin = state.origins?.find((o: { origin: string }) => o.origin.includes('localhost'))
  const entry = origin?.localStorage?.find((e: { name: string }) => e.name === 'sakka_token')
  if (!entry) throw new Error('No sakka_token found in auth state')
  return entry.value as string
}

async function adminFetch(path: string, options: RequestInit = {}) {
  return fetch(`${API}${path}`, {
    ...options,
    headers: {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${adminToken()}`,
      ...options.headers,
    },
  })
}

test.describe('Space Permissions', () => {
  // Create a secondary user once for all workflow tests, clean up after.
  let testUserId = -1
  const testUsername = `e2e_perm_${Date.now()}`

  test.beforeAll(async () => {
    const email = `perm-test-${Date.now()}@example.com`
    const createInvRes = await adminFetch('/admin/invitations', {
      method: 'POST',
      body: JSON.stringify({ email, role: 'author' }),
    })
    if (!createInvRes.ok) throw new Error('Failed to create invitation for permission test user')
    const { token } = await createInvRes.json() as { token: string }

    const registerRes = await fetch(`${API}/auth/register`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ username: testUsername, password: 'test_password_123', invitation_token: token }),
    })
    if (!registerRes.ok) throw new Error('Failed to register permission test user')
    const { user } = await registerRes.json() as { user: { id: number } }
    testUserId = user.id
  })

  test.afterAll(async () => {
    if (testUserId !== -1) {
      await adminFetch(`/admin/users/${testUserId}`, { method: 'DELETE' }).catch(() => {})
    }
    await adminFetch(`/admin/spaces/${SPACE_SLUG}/permissions/${testUserId}`, { method: 'DELETE' }).catch(() => {})
  })

  test('space editor shows permissions section', async ({ page }) => { // smoke test
    await page.goto(`/_kanri/spaces/${SPACE_SLUG}`)
    await expect(page.getByRole('heading', { name: 'Permissions' })).toBeVisible({ timeout: 5_000 })
    await expect(page.getByText(/grant specific users/i)).toBeVisible()
  })

  test('permissions section shows user dropdown and role selector', async ({ page }) => { // smoke test
    await page.goto(`/_kanri/spaces/${SPACE_SLUG}`)
    await expect(page.getByRole('heading', { name: 'Permissions' })).toBeVisible({ timeout: 5_000 })
    // User dropdown (native <select>) and Grant button should be present
    const userDropdown = page.locator('select').filter({ hasText: 'Select user...' })
    await expect(userDropdown).toBeVisible()
    await expect(page.getByRole('button', { name: 'Grant' })).toBeVisible()
  })

  test('permissions shows empty state when no explicit permissions', async ({ page }) => { // smoke test
    await page.goto(`/_kanri/spaces/${SPACE_SLUG}`)
    await expect(page.getByText(/no explicit permissions/i)).toBeVisible({ timeout: 5_000 })
  })

  test('grant button disabled when no user selected', async ({ page }) => { // smoke test
    await page.goto(`/_kanri/spaces/${SPACE_SLUG}`)
    await expect(page.getByRole('heading', { name: 'Permissions' })).toBeVisible({ timeout: 5_000 })
    const grantBtn = page.getByRole('button', { name: 'Grant' })
    await expect(grantBtn).toBeDisabled()
  })

  test('grant and revoke permission with API verification', async ({ page }) => {
    expect(testUserId).toBeGreaterThan(0)

    // Navigate to the example space editor
    await page.goto(`/_kanri/spaces/${SPACE_SLUG}`)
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
    const listRes = await adminFetch(`/admin/spaces/${SPACE_SLUG}/permissions`)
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
    const listAfterRes = await adminFetch(`/admin/spaces/${SPACE_SLUG}/permissions`)
    expect(listAfterRes.ok).toBeTruthy()
    const permsAfter = await listAfterRes.json() as Array<{ user_id: number }>
    expect(permsAfter.find(p => p.user_id === testUserId)).toBeUndefined()
  })
})
