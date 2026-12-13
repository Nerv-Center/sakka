import { test, expect } from './fixtures'

test.describe('Content', () => {
  test('search filters posts by title', async ({ page }) => {
    await page.goto('/_kanri/posts')
    await expect(page.getByText('Hello World')).toBeVisible()

    // Search for something that doesn't match
    await page.getByPlaceholder(/Search/).fill('nonexistent')
    await expect(page.getByText('No matching posts.')).toBeVisible()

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
    await page.getByRole('link', { name: 'Hello World' }).click()
    await expect(page).toHaveURL(/\/_kanri\/write\/example\/general\/hello-world/)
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

    const titleHeader = page.getByRole('columnheader', { name: 'Title' })
    const sortTitle = titleHeader.getByRole('button', { name: 'Title' })
    await sortTitle.click()
    await expect(titleHeader).toHaveAttribute('aria-sort', 'ascending')

    await sortTitle.click()
    await expect(titleHeader).toHaveAttribute('aria-sort', 'descending')

    // With one post, direction is exposed by the header rather than row order.
  })

  test('tag filter modal include/exclude cycling', async ({ page }) => {
    await page.goto('/_kanri/posts')
    await expect(page.getByText('Hello World')).toBeVisible()

    // Open modal
    await page.getByRole('button', { name: /Tags/ }).click()
    await expect(page.getByText('Filter by tags')).toBeVisible()

    // Click a tag — should become included (success tint)
    const tagRow = page.getByRole('dialog', { name: 'Filter by tags' }).locator('button', { hasText: 'intro' }).first()
    await tagRow.click()
    await expect(tagRow).toHaveClass(/bg-admin-success-soft/)

    // Click again — should become excluded (danger tint)
    await tagRow.click()
    await expect(tagRow).toHaveClass(/bg-admin-danger-soft/)

    // Click again — should return to neutral
    await tagRow.click()
    await expect(tagRow).not.toHaveClass(/bg-admin-success-soft/)
    await expect(tagRow).not.toHaveClass(/bg-admin-danger-soft/)
  })

  test('exclude tag hides matching posts', async ({ page }) => {
    await page.goto('/_kanri/posts')
    await expect(page.getByText('Hello World')).toBeVisible()

    // Open modal and exclude the "intro" tag
    await page.getByRole('button', { name: /Tags/ }).click()
    const tagRow = page.getByRole('dialog', { name: 'Filter by tags' }).locator('button', { hasText: 'intro' }).first()
    // Click twice: neutral → include → exclude
    await tagRow.click()
    await tagRow.click()
    await expect(tagRow).toHaveClass(/bg-admin-danger-soft/)

    // Close modal with Escape
    await page.keyboard.press('Escape')
    await expect(page.getByText('Filter by tags')).not.toBeVisible()

    // Hello World has the "intro" tag, so it should be hidden
    await expect(page.getByText('Hello World')).not.toBeVisible()

    // Exclude pill visible in the page (not modal)
    await expect(page.locator('#app span:has-text("-intro")')).toBeVisible()
  })
})
