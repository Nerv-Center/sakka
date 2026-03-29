import { test, expect } from '@playwright/test'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

test.describe('Users Page', () => {
  test('navigates to users via sidebar', async ({ page }) => { // smoke test
    await page.goto('/_kanri/')
    await page.getByRole('link', { name: 'Users' }).click()
    await page.waitForURL('**/users')
    await expect(page.getByRole('heading', { name: 'Users' })).toBeVisible()
  })

  test('shows user table with columns', async ({ page }) => { // smoke test
    await page.goto('/_kanri/users')
    await expect(page.getByText('Username')).toBeVisible()
    await expect(page.getByText('Role')).toBeVisible()
    await expect(page.getByText('Email')).toBeVisible()
    await expect(page.getByText('Created')).toBeVisible()
  })

  test('displays the e2e admin user', async ({ page }) => { // smoke test
    await page.goto('/_kanri/users')
    await expect(page.getByText('e2e_admin')).toBeVisible({ timeout: 5_000 })
  })

  test('changes a user role and verifies via API', async ({ page, request }) => {
    // Create a test user via invitation + registration
    const email = `role-test-${Date.now()}@example.com`
    const username = `e2e_role_${Date.now()}`

    const createInvRes = await request.post(`${API}/admin/invitations`, {
      data: { email, role: 'author' },
    })
    expect(createInvRes.ok()).toBeTruthy()
    const { token } = await createInvRes.json() as { token: string }

    // Register via the public auth endpoint (no auth header needed)
    const registerRes = await request.post(`${API}/auth/register`, {
      data: { username, password: 'test_password_123', invitation_token: token },
    })
    expect(registerRes.ok()).toBeTruthy()
    const { user: createdUser } = await registerRes.json() as { user: { id: number; role: string } }
    expect(createdUser.role).toBe('author')
    const userId = createdUser.id

    try {
      // Navigate to the users page and wait for the new user to appear
      await page.goto('/_kanri/users')
      await expect(page.getByText(username)).toBeVisible({ timeout: 5_000 })

      // The role dropdown has 5 options: admin, moderator, editor, author, viewer
      // Find the select in the row that contains the test username
      const userRow = page.locator('tr, [data-row]').filter({ hasText: username })
      const roleSelect = userRow.locator('select')
      await expect(roleSelect).toBeVisible()
      const options = roleSelect.locator('option')
      await expect(options).toHaveCount(5)

      // Change role from "author" to "editor"
      await roleSelect.selectOption('editor')

      // Wait briefly for the API call to complete (the dropdown change fires immediately)
      await page.waitForTimeout(500)

      // Verify via API that the role was persisted
      const listRes = await request.get(`${API}/admin/users`)
      expect(listRes.ok()).toBeTruthy()
      const { users } = await listRes.json() as { users: Array<{ id: number; role: string }> }
      const updated = users.find(u => u.id === userId)
      expect(updated).toBeDefined()
      expect(updated!.role).toBe('editor')
    } finally {
      // Clean up: delete the test user
      await request.delete(`${API}/admin/users/${userId}`)
    }
  })

  test('deletes a user and verifies via API', async ({ page, request }) => {
    // Create a test user via invitation + registration
    const email = `delete-test-${Date.now()}@example.com`
    const username = `e2e_del_${Date.now()}`

    const createInvRes = await request.post(`${API}/admin/invitations`, {
      data: { email, role: 'author' },
    })
    expect(createInvRes.ok()).toBeTruthy()
    const { token } = await createInvRes.json() as { token: string }

    const registerRes = await request.post(`${API}/auth/register`, {
      data: { username, password: 'test_password_123', invitation_token: token },
    })
    expect(registerRes.ok()).toBeTruthy()
    const { user: createdUser } = await registerRes.json() as { user: { id: number } }
    const userId = createdUser.id

    // Navigate to users page and verify the new user appears
    await page.goto('/_kanri/users')
    await expect(page.getByText(username)).toBeVisible({ timeout: 5_000 })

    // Click Delete on the test user's row
    const userRow = page.locator('tr, [data-row]').filter({ hasText: username })
    await userRow.getByRole('button', { name: /delete/i }).click()

    // Confirm in the modal
    const modal = page.locator('.fixed')
    await expect(modal.getByText(/permanently delete/i)).toBeVisible()
    await modal.getByRole('button', { name: 'Delete' }).click()

    // Verify the user is gone from the list
    await expect(page.getByText(username)).not.toBeVisible({ timeout: 5_000 })

    // Verify via API that the user no longer exists
    const listRes = await request.get(`${API}/admin/users`)
    expect(listRes.ok()).toBeTruthy()
    const { users } = await listRes.json() as { users: Array<{ id: number }> }
    expect(users.find(u => u.id === userId)).toBeUndefined()
  })
})
