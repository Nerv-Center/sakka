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

    // Set sidebar to floating mode via localStorage, then toggle it open
    await page.evaluate(() => localStorage.setItem('sakka-sidebar-mode', 'floating'))

    // Click the sidebar toggle button
    const sidebarBtn = page.locator('button[title="Open sidebar"]').or(
      page.locator('button[title="Close sidebar"]')
    ).first()
    await sidebarBtn.click()

    // The floating sidebar should be visible (Teleported to body)
    const sidebar = page.locator('.floating-sidebar')
    await expect(sidebar).toBeVisible({ timeout: 3_000 })

    // The toolbar's "Back to posts" button should still be visible and clickable
    // (not covered by the sidebar)
    const backBtn = page.locator('button[title="Back to posts"]')
    await expect(backBtn).toBeVisible()

    // Verify the sidebar uses position:fixed (not absolute inside the editor)
    const position = await sidebar.evaluate(el => getComputedStyle(el).position)
    expect(position).toBe('fixed')

    // The sidebar's top should be > 0 (below the toolbar, not at viewport top)
    const sidebarBox = await sidebar.boundingBox()
    expect(sidebarBox).not.toBeNull()
    expect(sidebarBox!.y).toBeGreaterThan(0)

    // The toolbar should be above the sidebar
    const toolbarBox = await backBtn.boundingBox()
    expect(toolbarBox).not.toBeNull()
    expect(toolbarBox!.y).toBeLessThan(sidebarBox!.y)

    // Close sidebar
    await page.locator('.floating-sidebar-backdrop').click()
    await expect(sidebar).not.toBeVisible()
  })
})
