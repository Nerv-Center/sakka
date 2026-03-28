import { test, expect, type Page } from '@playwright/test'

/** Dispatch Ctrl+K directly on the document so the global keydown listener fires
 *  regardless of which element (if any) currently holds keyboard focus. */
async function openPalette(page: Page) {
  await page.evaluate(() =>
    document.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'k', code: 'KeyK', ctrlKey: true, bubbles: true, cancelable: true }),
    ),
  )
}

test.describe('Command Palette', () => {
  // smoke test
  test('opens on Ctrl+K and closes on Escape', async ({ page }) => {
    await page.goto('/_kanri/')

    await openPalette(page)
    const input = page.getByPlaceholder('Search commands, posts, spaces…')
    await expect(input).toBeVisible()
    await expect(input).toBeFocused()

    await page.keyboard.press('Escape')
    await expect(input).not.toBeVisible()
  })

  // smoke test
  test('toggles closed on second Ctrl+K', async ({ page }) => {
    await page.goto('/_kanri/')

    await openPalette(page)
    await expect(page.getByPlaceholder('Search commands, posts, spaces…')).toBeVisible()

    await openPalette(page)
    await expect(page.getByPlaceholder('Search commands, posts, spaces…')).not.toBeVisible()
  })

  // smoke test
  test('closes on backdrop click', async ({ page }) => {
    await page.goto('/_kanri/')

    await openPalette(page)
    await expect(page.getByPlaceholder('Search commands, posts, spaces…')).toBeVisible()

    // Click the backdrop (top-left corner, outside the panel)
    await page.mouse.click(10, 10)
    await expect(page.getByPlaceholder('Search commands, posts, spaces…')).not.toBeVisible()
  })

  // smoke test
  test('shows navigation items by default', async ({ page }) => {
    await page.goto('/_kanri/')

    await openPalette(page)
    await expect(page.getByText('Navigation')).toBeVisible()
    await expect(page.getByRole('button', { name: /Dashboard/ })).toBeVisible()
    await expect(page.getByRole('button', { name: /^Posts/ })).toBeVisible()
    await expect(page.getByRole('button', { name: /Settings/ })).toBeVisible()
  })

  // smoke test
  test('filters navigation items by query', async ({ page }) => {
    await page.goto('/_kanri/')

    await openPalette(page)
    await page.getByPlaceholder('Search commands, posts, spaces…').fill('sett')

    // Only Settings should match among nav items
    await expect(page.getByRole('button', { name: /Settings/ })).toBeVisible()
    await expect(page.getByRole('button', { name: /Dashboard/ })).not.toBeVisible()
  })

  // smoke test
  test('shows post results when query matches', async ({ page }) => {
    await page.goto('/_kanri/')

    await openPalette(page)
    await page.getByPlaceholder('Search commands, posts, spaces…').fill('Hello')

    // Scaffold has "Hello World" post — its button appearing is sufficient proof the Posts group rendered
    await expect(page.getByRole('button', { name: /Hello World/ })).toBeVisible()
  })

  // smoke test
  test('navigates to post editor via click', async ({ page }) => {
    await page.goto('/_kanri/')

    await openPalette(page)
    await page.getByPlaceholder('Search commands, posts, spaces…').fill('Hello World')

    const postButton = page.getByRole('button', { name: /Hello World/ })
    await expect(postButton).toBeVisible()
    await postButton.click()

    // Should navigate to the editor
    await expect(page).toHaveURL(/\/_kanri\/editor\//)
    await expect(page.getByPlaceholder('Search commands, posts, spaces…')).not.toBeVisible()
  })

  // smoke test
  test('navigates via arrow keys and Enter', async ({ page }) => {
    await page.goto('/_kanri/')

    await openPalette(page)
    // Wait for the palette to fully open (async data fetch) before sending keys
    await expect(page.getByPlaceholder('Search commands, posts, spaces…')).toBeVisible()
    // Default shows nav items; ArrowDown moves from Dashboard (idx 0) to Posts (idx 1) then Enter
    await page.keyboard.press('ArrowDown')
    await page.keyboard.press('Enter')

    await expect(page).toHaveURL(/\/_kanri\/posts/)
    await expect(page.getByPlaceholder('Search commands, posts, spaces…')).not.toBeVisible()
  })

  // smoke test
  test('navigates to space editor via click', async ({ page }) => {
    await page.goto('/_kanri/')

    await openPalette(page)
    await page.getByPlaceholder('Search commands, posts, spaces…').fill('example')

    // Scaffold space is "example"
    const spaceButton = page.getByRole('button', { name: /example/i }).first()
    await expect(spaceButton).toBeVisible()
    await spaceButton.click()

    // Should navigate to spaces or editor route
    await expect(page).toHaveURL(/\/_kanri\/(spaces|editor)\//)
    await expect(page.getByPlaceholder('Search commands, posts, spaces…')).not.toBeVisible()
  })

  // smoke test
  test('shows no results for unmatched query', async ({ page }) => {
    await page.goto('/_kanri/')

    await openPalette(page)
    await page.getByPlaceholder('Search commands, posts, spaces…').fill('zxqwerty999')

    await expect(page.getByText('No results')).toBeVisible()
  })

  // smoke test
  test('clicking a nav item navigates correctly', async ({ page }) => {
    await page.goto('/_kanri/')

    await openPalette(page)
    await page.getByRole('button', { name: /^Posts$/ }).click()

    await expect(page).toHaveURL(/\/_kanri\/posts/)
    await expect(page.getByPlaceholder('Search commands, posts, spaces…')).not.toBeVisible()
  })
})
