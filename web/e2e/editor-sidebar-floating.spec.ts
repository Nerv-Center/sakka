import { test, expect } from '@playwright/test'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`
const SLUG = 'sidebar-float-test'

async function createPost(slug: string, title: string) {
  for (let attempt = 0; attempt < 3; attempt++) {
    await fetch(`${API}/spaces/example/general/posts/${slug}`, { method: 'DELETE' }).catch(() => {})
    await new Promise(r => setTimeout(r, 200 * (attempt + 1)))
    const res = await fetch(`${API}/spaces/example/general/posts`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ title, slug, body: `= ${title}\n\nContent.\n`, draft: false }),
    })
    if (res.ok) return
    if (attempt === 2) throw new Error(`createPost(${slug}) failed: ${res.status}`)
  }
}

async function deletePost(slug: string) {
  await fetch(`${API}/spaces/example/general/posts/${slug}`, { method: 'DELETE' }).catch(() => {})
}

test.describe.serial('Floating sidebar', () => {
  test.beforeAll(async () => { await createPost(SLUG, 'Sidebar Float Test') })
  test.afterAll(async () => { await deletePost(SLUG) })

  test('floating sidebar does not cover the toolbar', async ({ page }) => {
    await page.goto(`/_kanri/editor/example/general/${SLUG}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Set sidebar to floating mode via localStorage, then toggle it open.
    // Reload so the EditorPage picks up the new placement preference at mount.
    await page.evaluate(() => localStorage.setItem('sakka-sidebar-mode', 'floating'))
    await page.reload()
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Click the outline rail toggle in the left rail (stable testid).
    const railToggle = page.locator('[data-testid="left-rail-rail"]')
    await railToggle.click()

    // The floating sidebar should be visible (Teleported to body).
    const sidebar = page.locator('.floating-sidebar')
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
    await page.locator('.floating-sidebar-backdrop').click({ position: { x: 5, y: 5 } })
    await expect(sidebar).not.toBeVisible()
  })
})
