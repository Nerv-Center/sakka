import { test, expect } from './fixtures'
import { ensureNotesSpace, seedPost, deletePost } from './_helpers'

// The floating sidebar belongs to the Typst editor, which /write opens for
// notes, so this spec drives it on a note in a notes space.
const SPACE = 'float-notes-e2e'
const SLUG = 'sidebar-float-test'

test.describe.serial('Floating sidebar', () => {
  test.beforeAll(async () => {
    await ensureNotesSpace(SPACE, 'Float Notes E2E')
    await seedPost(SLUG, 'Sidebar Float Test', { space: SPACE })
  })
  test.afterAll(async () => { await deletePost(SLUG, { space: SPACE }) })

  test('floating sidebar does not cover the toolbar', async ({ page }) => {
    await page.goto(`/_kanri/write/${SPACE}/general/${SLUG}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Set sidebar to floating mode via localStorage, then toggle it open.
    // Reload so the Typst editor reads the new placement preference at mount.
    await page.evaluate(() => localStorage.setItem('sakka-sidebar-mode', 'floating'))
    await page.reload()
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Click the outline rail toggle in the left rail (stable testid).
    const railToggle = page.locator('[data-testid="left-rail-rail"]')
    await railToggle.click()

    // The floating sidebar should be visible (Teleported to body).
    const sidebar = page.locator('.editor-sidebar-floating')
    await expect(sidebar).toBeVisible({ timeout: 3_000 })

    // The top bar's search input is always rendered and lives in the top bar
    // (which must stay above the floating overlay, not covered by it).
    const topBarSearch = page.locator('[data-testid="top-bar-search"]')
    await expect(topBarSearch).toBeVisible()

    // Verify the sidebar uses position:fixed (not absolute inside the editor).
    const position = await sidebar.evaluate(el => getComputedStyle(el).position)
    expect(position).toBe('fixed')

    // The sidebar's top should be > 0 (below the top bar, not at viewport top).
    const sidebarBox = await sidebar.boundingBox()
    expect(sidebarBox).not.toBeNull()
    expect(sidebarBox!.y).toBeGreaterThan(0)

    // The top bar should be above the sidebar.
    const topBarBox = await topBarSearch.boundingBox()
    expect(topBarBox).not.toBeNull()
    expect(topBarBox!.y).toBeLessThan(sidebarBox!.y)

    // Click the backdrop to close.
    await page.locator('.editor-sidebar-floating-backdrop').click({ position: { x: 5, y: 5 } })
    await expect(sidebar).not.toBeVisible()
  })
})
