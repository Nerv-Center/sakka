import { test, expect } from '@playwright/test'

test.describe('Content', () => {
  test('shows post list with scaffold post', async ({ page }) => {
    await page.goto('/_admin/content')
    await expect(page.getByRole('heading', { name: 'Content' })).toBeVisible()
    // Should show the scaffold hello-world post
    await expect(page.getByText('Hello World')).toBeVisible()
    await expect(page.getByText('example/general')).toBeVisible()
  })

  test('search filters posts by title', async ({ page }) => {
    await page.goto('/_admin/content')
    // Wait for table to load
    await expect(page.getByText('Hello World')).toBeVisible()

    // Search for something that doesn't match
    await page.getByPlaceholder('Search posts...').fill('nonexistent')
    await expect(page.getByText('No posts match your filters.')).toBeVisible()

    // Clear and search for existing
    await page.getByPlaceholder('Search posts...').fill('Hello')
    await expect(page.getByText('Hello World')).toBeVisible()
  })

  test('click post title navigates to editor', async ({ page }) => {
    await page.goto('/_admin/content')
    await expect(page.getByText('Hello World')).toBeVisible()
    await page.getByRole('button', { name: 'Hello World' }).click()
    await expect(page).toHaveURL(/\/_admin\/editor\/example\/general\/hello-world/)
  })

  test('new post button navigates to editor', async ({ page }) => {
    await page.goto('/_admin/content')
    await expect(page.getByRole('heading', { name: 'Content' })).toBeVisible()
    await page.getByRole('button', { name: 'New Post' }).click()
    await expect(page).toHaveURL(/\/_admin\/editor$/)
  })
})
