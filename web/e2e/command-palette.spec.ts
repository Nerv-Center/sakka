import { test, expect, type Page } from './fixtures'

// The global command palette (notes/posts/spaces search + nav) is mounted on
// the writing surface, NOT the admin shell. On shell routes (/admin/*, /s/*,
// /home) the scope-primary shell runs its own ⌘K "jump to a room" launcher
// instead — a different component with different copy. So these tests open the
// palette from the editor route, where App.vue keeps it available and wires
// Ctrl+K to it.
const EDITOR_ROUTE = '/_kanri/write/example/general'
const PLACEHOLDER = 'Search notes, commands, spaces… ( # for tag )'

/** Dispatch Ctrl+K directly on the document so the global keydown listener fires
 *  regardless of which element (if any) currently holds keyboard focus. */
async function openPalette(page: Page) {
  await page.evaluate(() =>
    document.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'k', code: 'KeyK', ctrlKey: true, bubbles: true, cancelable: true }),
    ),
  )
}

/** Land on the editor (palette host) and wait for it to settle. */
async function gotoEditor(page: Page) {
  await page.goto(EDITOR_ROUTE)
  // The visual editor's body mounting confirms the bare editor route is live
  // and the global Ctrl+K handler is attached.
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeVisible({ timeout: 10_000 })
}

/** A palette result by its accessible name; the editor behind the palette has buttons of its own, such as Posts. */
function result(page: Page, name: RegExp) {
  return page.getByRole('button', { name }).and(page.locator('[data-testid^="palette-result-"]'))
}

test.describe('Command Palette', () => {
  // smoke test
  test('opens on Ctrl+K and closes on Escape', async ({ page }) => {
    await gotoEditor(page)

    await openPalette(page)
    const input = page.getByPlaceholder(PLACEHOLDER)
    await expect(input).toBeVisible()
    await expect(input).toBeFocused()

    await page.keyboard.press('Escape')
    await expect(input).not.toBeVisible()
  })

  // smoke test
  test('toggles closed on second Ctrl+K', async ({ page }) => {
    await gotoEditor(page)

    await openPalette(page)
    await expect(page.getByPlaceholder(PLACEHOLDER)).toBeVisible()

    await openPalette(page)
    await expect(page.getByPlaceholder(PLACEHOLDER)).not.toBeVisible()
  })

  // smoke test
  test('closes on backdrop click', async ({ page }) => {
    await gotoEditor(page)

    await openPalette(page)
    await expect(page.getByPlaceholder(PLACEHOLDER)).toBeVisible()

    // Click the backdrop (top-left corner, outside the panel)
    await page.mouse.click(10, 10)
    await expect(page.getByPlaceholder(PLACEHOLDER)).not.toBeVisible()
  })

  // smoke test
  test('shows navigation items by default', async ({ page }) => {
    await gotoEditor(page)

    await openPalette(page)
    // The default (empty-query) view groups nav + create actions under "Commands".
    await expect(page.getByText('Commands')).toBeVisible()
    await expect(result(page, /Dashboard/)).toBeVisible()
    await expect(result(page, /^Posts/)).toBeVisible()
    await expect(result(page, /Settings/)).toBeVisible()
  })

  // smoke test
  test('filters navigation items by query', async ({ page }) => {
    await gotoEditor(page)

    await openPalette(page)
    await page.getByPlaceholder(PLACEHOLDER).fill('sett')

    // Only Settings should match among nav items
    await expect(result(page, /Settings/)).toBeVisible()
    await expect(result(page, /Dashboard/)).not.toBeVisible()
  })

  // smoke test
  test('shows post results when query matches', async ({ page }) => {
    await gotoEditor(page)

    await openPalette(page)
    await page.getByPlaceholder(PLACEHOLDER).fill('Hello')

    // Scaffold has "Hello World" post — its button appearing is sufficient proof the Posts group rendered
    await expect(result(page, /Hello World/).first()).toBeVisible()
  })

  // smoke test
  test('navigates to post editor via click', async ({ page }) => {
    await gotoEditor(page)

    await openPalette(page)
    await page.getByPlaceholder(PLACEHOLDER).fill('Hello World')

    const postButton = result(page, /Hello World/).first()
    await expect(postButton).toBeVisible()
    await postButton.click()

    // A post result opens it in the writing surface (/write/<space>/<cat>/<slug>).
    await expect(page).toHaveURL(/\/_kanri\/write\/example\/general\/hello-world/)
    await expect(page.getByPlaceholder(PLACEHOLDER)).not.toBeVisible()
  })

  // smoke test
  test('navigates via arrow keys and Enter', async ({ page }) => {
    await gotoEditor(page)

    await openPalette(page)
    await expect(page.getByPlaceholder(PLACEHOLDER)).toBeVisible()
    // Filter to a single, stable command so the selection is deterministic
    // regardless of how many recent posts the concurrent suite has churned into
    // the default view. ArrowDown selects Dashboard; Enter follows it.
    await page.getByPlaceholder(PLACEHOLDER).fill('Dashboard')
    await expect(result(page, /Dashboard/)).toBeVisible()
    await page.keyboard.press('ArrowDown')
    await page.keyboard.press('Enter')

    await expect(page).toHaveURL(/\/_kanri\/admin\/dashboard/)
    await expect(page.getByPlaceholder(PLACEHOLDER)).not.toBeVisible()
  })

  // smoke test
  test('navigates to a space via click', async ({ page }) => {
    await gotoEditor(page)

    await openPalette(page)
    await page.getByPlaceholder(PLACEHOLDER).fill('example')

    // The Space result (label "Example") is distinct from the post result; it is
    // the last "Example…" button. Clicking it routes into that space.
    const spaceButton = result(page, /^Example/).last()
    await expect(spaceButton).toBeVisible()
    await spaceButton.click()

    await expect(page).toHaveURL(/\/_kanri\/s\/example$/)
    await expect(page.getByPlaceholder(PLACEHOLDER)).not.toBeVisible()
  })

  // smoke test
  test('clicking a nav item navigates correctly', async ({ page }) => {
    await gotoEditor(page)

    await openPalette(page)
    await result(page, /^Posts$/).click()

    await expect(page).toHaveURL(/\/_kanri\/admin\/posts/)
    await expect(page.getByPlaceholder(PLACEHOLDER)).not.toBeVisible()
  })
})
