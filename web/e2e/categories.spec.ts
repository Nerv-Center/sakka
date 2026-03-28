import { test, expect } from '@playwright/test'

test.describe('Categories in Space Editor', () => {
  test('shows categories section with general', async ({ page }) => { // smoke test
    await page.goto('/_kanri/spaces/example')
    await expect(page.getByRole('heading', { name: 'Categories' })).toBeVisible()
    // General category name button
    await expect(page.getByRole('button', { name: 'General' })).toBeVisible()
    // General shows post count
    await expect(page.getByText(/\d+ posts?/).first()).toBeVisible()
  })

  test('general category has no delete button', async ({ page }) => { // smoke test
    await page.goto('/_kanri/spaces/example')
    await expect(page.getByRole('heading', { name: 'Categories' })).toBeVisible()

    // Find the General category row — it should NOT have a trash icon
    const generalRow = page.locator('.divide-y > div').filter({ hasText: 'General' })
    await expect(generalRow).toBeVisible()
    await expect(generalRow.locator('[title="Delete category"]')).not.toBeVisible()
  })

  test('create new category', async ({ page }) => {
    await page.goto('/_kanri/spaces/example')
    const catSection = page.locator('div.bg-white', { has: page.getByRole('heading', { name: 'Categories' }) })
    await expect(catSection).toBeVisible()

    // Click "New" to open inline form
    await catSection.getByRole('button', { name: 'New', exact: true }).click()

    // Fill category name and create
    const input = page.getByPlaceholder('Category name')
    await expect(input).toBeVisible()
    await input.fill('E2E Test Category')
    await page.getByRole('button', { name: 'Create' }).click()

    // New category should appear in the list
    await expect(page.getByText('E2E Test Category')).toBeVisible({ timeout: 5000 })
    await expect(page.getByText('e2e-test-category')).toBeVisible()
    await expect(page.getByText('0 posts').first()).toBeVisible()

    // Verify persistence via API
    const response = await page.request.get('/api/spaces/example/categories')
    const cats = await response.json()
    expect(cats.some((c: any) => c.slug === 'e2e-test-category')).toBe(true)

    // Clean up
    await page.request.delete('/api/spaces/example/categories/e2e-test-category',
      { data: {} })
  })

  test('rename category by clicking name', async ({ page }) => {
    await page.goto('/_kanri/spaces/example')
    const catSection = page.locator('div.bg-white', { has: page.getByRole('heading', { name: 'Categories' }) })
    await expect(catSection).toBeVisible()

    // First create a category to rename
    await catSection.getByRole('button', { name: 'New', exact: true }).click()
    const newInput = page.getByPlaceholder('Category name')
    await newInput.fill('Rename Me')
    await page.getByRole('button', { name: 'Create' }).click()
    await expect(page.getByRole('button', { name: 'Rename Me' })).toBeVisible({ timeout: 5000 })

    // Click the category name to start editing
    await page.getByRole('button', { name: 'Rename Me' }).click()

    // Should show an inline input — find it within the category list
    const editInput = page.locator('.divide-y input[type="text"]')
    await expect(editInput).toBeVisible()
    await editInput.clear()
    await editInput.fill('Renamed Category')
    await editInput.press('Enter')

    // Renamed category should appear
    await expect(page.getByRole('button', { name: 'Renamed Category' })).toBeVisible({ timeout: 5000 })

    // Verify persistence via API
    const response = await page.request.get('/api/spaces/example/categories')
    const cats = await response.json()
    expect(cats.some((c: any) => c.slug === 'renamed-category')).toBe(true)

    // Clean up
    await page.request.delete('/api/spaces/example/categories/renamed-category',
      { data: {} })
  })

  test('delete empty category with confirm modal', async ({ page }) => {
    await page.goto('/_kanri/spaces/example')
    const catSection = page.locator('div.bg-white', { has: page.getByRole('heading', { name: 'Categories' }) })
    await expect(catSection).toBeVisible()

    // Create an empty category to delete
    await catSection.getByRole('button', { name: 'New', exact: true }).click()
    const input = page.getByPlaceholder('Category name')
    await input.fill('Delete Me Empty')
    await page.getByRole('button', { name: 'Create' }).click()
    await expect(page.getByRole('button', { name: 'Delete Me Empty' })).toBeVisible({ timeout: 5000 })

    // Click delete icon
    const catRow = page.locator('.divide-y > div').filter({ hasText: 'Delete Me Empty' })
    await catRow.locator('[title="Delete category"]').click()

    // Simple confirm modal for empty category
    await expect(page.getByText('This category is empty')).toBeVisible()
    // Click the confirm "Delete" button inside the modal
    await page.getByRole('button', { name: 'Delete', exact: true }).click()

    // Category should be gone
    await expect(page.getByRole('button', { name: 'Delete Me Empty' })).not.toBeVisible({ timeout: 5000 })
  })

  test('delete category with posts shows picker modal', async ({ page }) => {
    const baseUrl = `http://localhost:${process.env.TEST_PORT || 4445}`

    // Clean up leftover artifacts from prior runs
    await fetch(`${baseUrl}/api/spaces/example/general/posts/test-post-in-category`, { method: 'DELETE' })
    await fetch(`${baseUrl}/api/trash/example/general/test-post-in-category`, { method: 'DELETE' })
    await fetch(`${baseUrl}/api/spaces/example/has-posts/posts/test-post-in-category`, { method: 'DELETE' })
    await fetch(`${baseUrl}/api/trash/example/has-posts/test-post-in-category`, { method: 'DELETE' })
    await fetch(`${baseUrl}/api/spaces/example/categories/has-posts`, {
      method: 'DELETE',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({}),
    })

    // Create a post in a new category via API
    await fetch(`${baseUrl}/api/spaces/example/categories`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ name: 'Has Posts' }),
    })
    await fetch(`${baseUrl}/api/spaces/example/has-posts/posts`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        title: 'Test Post In Category',
        body: '= Test\n\nContent here.',
      }),
    })

    await page.goto('/_kanri/spaces/example')
    await expect(page.getByRole('heading', { name: 'Categories' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Has Posts' })).toBeVisible({ timeout: 5000 })

    // Click delete icon for "Has Posts"
    const catRow = page.locator('.divide-y > div').filter({ hasText: 'Has Posts' })
    await catRow.locator('[title="Delete category"]').click()

    // Post picker modal should show
    await expect(page.getByText('1 post will be redistributed')).toBeVisible()
    await expect(page.getByText('Test Post In Category')).toBeVisible()

    // Without selecting anything, all posts go to General
    await expect(page.getByText(/will be moved to General/)).toBeVisible()

    // Click Move & Delete
    await page.getByRole('button', { name: 'Move & Delete' }).click()

    // Wait for modal to close, then category should be gone from the list
    await expect(page.getByRole('button', { name: 'Has Posts' })).not.toBeVisible({ timeout: 5000 })
  })

  test('backend rejects deleting general via API', async ({ page }) => {
    const baseUrl = `http://localhost:${process.env.TEST_PORT || 4445}`
    const res = await fetch(`${baseUrl}/api/spaces/example/categories/general`, {
      method: 'DELETE',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({}),
    })
    expect(res.status).toBe(400)
    const body = await res.json()
    expect(body.error).toContain('cannot be deleted')
  })
})
