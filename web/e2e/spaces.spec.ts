import { test, expect } from '@playwright/test'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

test.describe('Spaces', () => {
  test.afterAll(async ({ request }) => {
    // Clean up test space if it exists
    await request.delete(`${API}/spaces/e2e-test-blog`).catch(() => {})
  })

  test('shows spaces list', async ({ page }) => { // smoke test
    await page.goto('/_kanri/spaces')
    await expect(page.getByRole('heading', { name: 'Spaces', exact: true })).toBeVisible()
    // Scaffold has "example" space
    await expect(page.getByText('Example', { exact: true })).toBeVisible()
  })

  test('create new space', async ({ page }) => {
    await page.goto('/_kanri/spaces')

    // Click New Space
    await page.getByRole('button', { name: 'New Space' }).click()

    // Fill name
    const nameInput = page.getByPlaceholder('e.g. Anime')
    await nameInput.fill('E2E Test Blog')

    // Create
    await page.getByRole('button', { name: 'Create' }).click()

    // Should appear in list
    await expect(page.getByText('E2E Test Blog')).toBeVisible({ timeout: 5000 })
    await expect(page.getByText('e2e-test-blog')).toBeVisible()

    // Verify persistence via API
    const response = await page.request.get('/api/spaces')
    const spaces = await response.json()
    expect(spaces.some((s: any) => s.slug === 'e2e-test-blog')).toBe(true)
  })
})
