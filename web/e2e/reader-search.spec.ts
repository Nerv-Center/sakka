import { test, expect, type Page } from '@playwright/test'

/** The E2E scaffold serves the reader (blog) on the root and the admin on /_kanri/.
 *  The reader search is a vanilla-JS modal triggered by Ctrl+K or the search button.
 *  It fetches /search-index.json lazily and filters client-side. */

async function openSearch(page: Page) {
  await page.evaluate(() =>
    document.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'k', code: 'KeyK', ctrlKey: true, bubbles: true, cancelable: true }),
    ),
  )
}

test.describe('Reader Search', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/')
  })

  // smoke test
  test('opens search modal via Ctrl+K', async ({ page }) => {
    await openSearch(page)

    const dialog = page.locator('#search-overlay')
    await expect(dialog).toBeVisible()

    const input = page.locator('#search-input')
    await expect(input).toBeVisible()
    await expect(input).toBeFocused()
  })

  // smoke test
  test('opens search modal via search button', async ({ page }) => {
    await page.locator('#search-trigger').click()

    const dialog = page.locator('#search-overlay')
    await expect(dialog).toBeVisible()
    await expect(page.locator('#search-input')).toBeFocused()
  })

  // smoke test
  test('closes on Escape', async ({ page }) => {
    await openSearch(page)
    await expect(page.locator('#search-overlay')).toBeVisible()

    await page.keyboard.press('Escape')
    await expect(page.locator('#search-overlay')).not.toBeVisible()
  })

  // smoke test
  test('closes on backdrop click', async ({ page }) => {
    await openSearch(page)
    await expect(page.locator('#search-overlay')).toBeVisible()

    // Click on the overlay background (top-left corner)
    await page.locator('#search-overlay').click({ position: { x: 5, y: 5 } })
    await expect(page.locator('#search-overlay')).not.toBeVisible()
  })

  // smoke test
  test('shows hint text when empty', async ({ page }) => {
    await openSearch(page)
    await expect(page.locator('#search-hint')).toBeVisible()
    await expect(page.locator('#search-hint')).toContainText('Search posts, wiki pages, notes')
  })

  // smoke test
  test('finds content by title', async ({ page }) => {
    await openSearch(page)
    await page.locator('#search-input').fill('Hello')

    // Scaffold has a "Hello World" post
    const result = page.locator('#search-results a').first()
    await expect(result).toBeVisible()
    await expect(result.locator('.search-title')).toContainText('Hello World')
  })

  // smoke test
  test('shows type badge on results', async ({ page }) => {
    await openSearch(page)
    await page.locator('#search-input').fill('Hello')

    const result = page.locator('#search-results a').first()
    await expect(result).toBeVisible()

    // Type badge should exist
    const typeBadge = result.locator('.search-type')
    await expect(typeBadge).toBeVisible()
    await expect(typeBadge).toHaveText('Post')
  })

  // smoke test
  test('shows space and category in meta', async ({ page }) => {
    await openSearch(page)
    await page.locator('#search-input').fill('Hello')

    const meta = page.locator('#search-results .search-meta').first()
    await expect(meta).toBeVisible()
    // Should contain space name at minimum
    await expect(meta).not.toHaveText('')
  })

  // smoke test
  test('hides hint when typing', async ({ page }) => {
    await openSearch(page)
    await expect(page.locator('#search-hint')).toBeVisible()

    await page.locator('#search-input').fill('test')
    await expect(page.locator('#search-hint')).not.toBeVisible()
  })

  // smoke test
  test('shows no-results message for unmatched query', async ({ page }) => {
    await openSearch(page)
    await page.locator('#search-input').fill('zxqwerty999nonexistent')

    const noResults = page.locator('.search-no-results')
    await expect(noResults).toBeVisible()
    await expect(noResults).toContainText('No results')
  })

  // smoke test
  test('navigates to result on click', async ({ page }) => {
    await openSearch(page)
    await page.locator('#search-input').fill('Hello')

    const result = page.locator('#search-results a').first()
    await expect(result).toBeVisible()
    await result.click()

    // Should navigate away from the homepage
    await expect(page).not.toHaveURL(/^\/$/)
  })

  // smoke test
  test('keyboard navigation works', async ({ page }) => {
    await openSearch(page)
    await page.locator('#search-input').fill('Hello')
    await expect(page.locator('#search-results a').first()).toBeVisible()

    // ArrowDown should move focus to the first result
    await page.keyboard.press('ArrowDown')
    const firstResult = page.locator('#search-results a').first()
    await expect(firstResult).toBeFocused()
  })

  // smoke test
  test('toggles closed on second Ctrl+K', async ({ page }) => {
    await openSearch(page)
    await expect(page.locator('#search-overlay')).toBeVisible()

    await openSearch(page)
    await expect(page.locator('#search-overlay')).not.toBeVisible()
  })

  test('search-index.json contains type and category fields', async ({ page }) => {
    const index = await page.evaluate(async () => {
      const r = await fetch('/search-index.json')
      return r.json()
    })

    expect(Array.isArray(index)).toBe(true)
    expect(index.length).toBeGreaterThan(0)

    // Every entry should have the new fields
    for (const entry of index) {
      expect(entry).toHaveProperty('type')
      expect(entry).toHaveProperty('category')
      expect(entry).toHaveProperty('title')
      expect(entry).toHaveProperty('url')
      expect(entry).toHaveProperty('space')
      expect(['blog', 'wiki', 'notes']).toContain(entry.type)
    }
  })
})
