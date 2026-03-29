import { test, expect } from '@playwright/test'

test.describe('Categories in Space Editor', () => {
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

})
