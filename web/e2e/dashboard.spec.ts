import { test, expect } from '@playwright/test'

test.describe('Dashboard', () => {
  test('shows heading and stat cards', async ({ page }) => {
    await page.goto('/_admin/')
    await expect(page.getByRole('heading', { name: 'Dashboard' })).toBeVisible()

    // Stat cards should show at least 1 post (scaffold has hello-world)
    await expect(page.getByText('Total Posts')).toBeVisible()
    // "Published" appears both as stat card and post badge — target the stat card
    await expect(page.locator('.grid >> text=Published')).toBeVisible()
    await expect(page.getByText('Drafts')).toBeVisible()
    await expect(page.locator('.grid >> text=Spaces')).toBeVisible()
  })

  test('shows recent posts', async ({ page }) => {
    await page.goto('/_admin/')
    await expect(page.getByText('Recent Posts')).toBeVisible()
    // Scaffold has the hello-world post (title is "Hello World" in scaffold)
    await expect(page.getByText('Hello World')).toBeVisible()
  })

  test('new post button opens creation modal', async ({ page }) => {
    await page.goto('/_admin/')
    await page.getByRole('button', { name: 'New Post' }).click()
    await expect(page.getByRole('heading', { name: 'New Post' })).toBeVisible()
  })

  test('view all link navigates to posts', async ({ page }) => {
    await page.goto('/_admin/')
    await page.getByText('View all').click()
    await expect(page).toHaveURL(/\/_admin\/posts/)
  })
})
