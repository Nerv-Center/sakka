import { test, expect } from '@playwright/test'

test.describe('Content', () => {
  test('search filters posts by title', async ({ page }) => {
    await page.goto('/_kanri/posts')
    await expect(page.getByText('Hello World')).toBeVisible()

    // Search for something that doesn't match
    await page.getByPlaceholder(/Search/).fill('nonexistent')
    await expect(page.getByText('No posts match your filters.')).toBeVisible()

    // Clear and search for existing
    await page.getByPlaceholder(/Search/).fill('Hello')
    await expect(page.getByText('Hello World')).toBeVisible()
  })

  test('search matches tags', async ({ page }) => {
    await page.goto('/_kanri/posts')
    await expect(page.getByText('Hello World')).toBeVisible()

    // Search for a tag name
    await page.getByPlaceholder(/Search/).fill('intro')
    await expect(page.getByText('Hello World')).toBeVisible()
  })

  test('search matches slug', async ({ page }) => {
    await page.goto('/_kanri/posts')
    await expect(page.getByText('Hello World')).toBeVisible()

    await page.getByPlaceholder(/Search/).fill('hello-world')
    await expect(page.getByText('Hello World')).toBeVisible()
  })

  test('click post title navigates to editor', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/posts')
    await expect(page.getByText('Hello World')).toBeVisible()
    await page.getByRole('button', { name: 'Hello World' }).click()
    await expect(page).toHaveURL(/\/_kanri\/editor\/example\/general\/hello-world/)
  })

  test('clicking tag in table adds include filter', async ({ page }) => {
    await page.goto('/_kanri/posts')
    await expect(page.getByText('Hello World')).toBeVisible()

    // Click the "intro" tag in the table row
    await page.locator('td button:has-text("intro")').click()

    // Active include pill should appear
    await expect(page.locator('span:has-text("+intro")')).toBeVisible()

    // Verify the post with the matching tag is still visible
    await expect(page.getByText('Hello World')).toBeVisible()
  })

  test('include tag pill clears on click', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/posts')
    await expect(page.getByText('Hello World')).toBeVisible()

    // Apply a tag include
    await page.locator('td button:has-text("intro")').click()
    const pill = page.locator('span:has-text("+intro")')
    await expect(pill).toBeVisible()

    // Click the × on the pill
    await pill.locator('button').click()
    await expect(pill).not.toBeVisible()
  })

  test('sort by title toggles direction', async ({ page }) => {
    await page.goto('/_kanri/posts')
    await expect(page.getByText('Hello World')).toBeVisible()

    // Click Title header to sort ascending
    await page.locator('th:has-text("Title")').click()
    await expect(page.locator('th:has-text("Title") .i-carbon-arrow-up')).toBeVisible()

    // Click again to sort descending
    await page.locator('th:has-text("Title")').click()
    await expect(page.locator('th:has-text("Title") .i-carbon-arrow-down')).toBeVisible()

    // Note: with a single post, sort direction doesn't change visible order.
    // This test verifies the sort indicator toggles correctly.
  })

  test('tag filter modal include/exclude cycling', async ({ page }) => {
    await page.goto('/_kanri/posts')
    await expect(page.getByText('Hello World')).toBeVisible()

    // Open modal
    await page.getByRole('button', { name: /Tags/ }).click()
    await expect(page.getByText('Filter by Tags')).toBeVisible()

    // Click a tag — should become included (teal bg)
    const tagRow = page.locator('.fixed button:has-text("intro")').first()
    await tagRow.click()
    await expect(tagRow).toHaveClass(/bg-teal-50/)

    // Click again — should become excluded (red bg)
    await tagRow.click()
    await expect(tagRow).toHaveClass(/bg-red-50/)

    // Click again — should return to neutral
    await tagRow.click()
    await expect(tagRow).not.toHaveClass(/bg-teal-50/)
    await expect(tagRow).not.toHaveClass(/bg-red-50/)
  })

  test('exclude tag hides matching posts', async ({ page }) => {
    await page.goto('/_kanri/posts')
    await expect(page.getByText('Hello World')).toBeVisible()

    // Open modal and exclude the "intro" tag
    await page.getByRole('button', { name: /Tags/ }).click()
    const tagRow = page.locator('.fixed button:has-text("intro")').first()
    // Click twice: neutral → include → exclude
    await tagRow.click()
    await tagRow.click()
    await expect(tagRow).toHaveClass(/bg-red-50/)

    // Close modal with Escape
    await page.keyboard.press('Escape')
    await expect(page.getByText('Filter by Tags')).not.toBeVisible()

    // Hello World has the "intro" tag, so it should be hidden
    await expect(page.getByText('Hello World')).not.toBeVisible()

    // Exclude pill visible in the page (not modal)
    await expect(page.locator('#app span:has-text("-intro")')).toBeVisible()
  })
})
