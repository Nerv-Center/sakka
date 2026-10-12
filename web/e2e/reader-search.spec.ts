import { test, expect, type Page } from './fixtures'

/** The E2E scaffold serves the reader (blog) on the root and the admin on /_kanri/.
 *  The reader search is a vanilla-JS modal triggered by Ctrl+K or the search button.
 *  It fetches /search-index.json lazily and filters client-side. */

/** Dispatch a single Ctrl+K (toggles the search modal). */
async function pressSearchHotkey(page: Page) {
  await page.evaluate(() =>
    document.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'k', code: 'KeyK', ctrlKey: true, bubbles: true, cancelable: true }),
    ),
  )
}

/** Open the search modal reliably. search.js (static theme) attaches the Ctrl+K
 *  listener when it executes, and builds #search-overlay lazily on first open;
 *  under a freshly-built per-worker server the first keydown can land a tick
 *  before the listener attaches, so retry until the overlay appears — pressing
 *  only while it is closed, so we never toggle it shut. */
async function openSearch(page: Page) {
  await expect(async () => {
    if (!(await page.locator('#search-overlay').isVisible())) {
      await pressSearchHotkey(page)
    }
    await expect(page.locator('#search-overlay')).toBeVisible({ timeout: 500 })
  }).toPass({ timeout: 10_000 })
}

/** Poll /search-index.json until it lists `title`. Under the full concurrent
 *  suite a sibling spec's site rebuild briefly regenerates the index, so wait
 *  for it to settle before driving the modal (which fetches it once on open). */
async function waitForIndexEntry(page: Page, title: string) {
  await expect(async () => {
    const titles = await page.evaluate(async () => {
      const r = await fetch('/search-index.json', { cache: 'no-store' })
      return ((await r.json()) as Array<{ title: string }>).map(e => e.title)
    })
    expect(titles).toContain(title)
  }).toPass({ timeout: 15_000 })
}

test.describe('Reader Search', () => {
  test.beforeEach(async ({ page }) => {
    // Await a complete public-site build before the reader page
    // requests its deferred search script and the search index.
    const build = await page.request.post('/api/build')
    expect(build.ok(), await build.text()).toBe(true)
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
  test('finds content by title', async ({ page }) => {
    await waitForIndexEntry(page, 'Hello World')
    await openSearch(page)
    await page.locator('#search-input').fill('Hello')

    // Scaffold has a "Hello World" post
    const result = page.locator('#search-results a').first()
    await expect(result).toBeVisible()
    await expect(result.locator('.search-title')).toContainText('Hello World')
  })

  // smoke test
  test('hides hint when typing', async ({ page }) => {
    await openSearch(page)
    await expect(page.locator('#search-hint')).toBeVisible()

    await page.locator('#search-input').fill('test')
    await expect(page.locator('#search-hint')).not.toBeVisible()
  })

  // smoke test
  test('navigates to result on click', async ({ page }) => {
    await waitForIndexEntry(page, 'Hello World')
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
    await waitForIndexEntry(page, 'Hello World')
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

    // Second Ctrl+K toggles it shut (raw press, not the open-retry helper).
    await pressSearchHotkey(page)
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
