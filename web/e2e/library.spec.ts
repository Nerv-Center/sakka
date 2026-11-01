import { test, expect, type Page } from './fixtures'
import { apiFetch } from './_helpers'

const MODULE_NAME = 'e2e-test-module'

// Browse is a UI test, so keep its catalog deterministic. The production
// /api/packages endpoint cold-loads packages.typst.org; relying on that here
// makes an otherwise local E2E suite fail when the external registry is slow
// or unavailable. Installation itself still uses the real /api/lib PUT and
// subsequent list/delete endpoints.
const CATALOG_BUNDLES = [
  {
    slug: 'note-me',
    name: 'Note Me',
    description: 'Deterministic admonition bundle fixture.',
    package: 'note-me',
    version: '0.6.0',
    template: '// Note Me E2E fixture\n#let note(body) = [Note: #body]\n',
    installed: false,
    update_available: false,
    frozen: false,
  },
  {
    slug: 'datify',
    name: 'Datify',
    description: 'Deterministic date bundle fixture.',
    package: 'datify',
    version: '0.1.3',
    template: '// Datify E2E fixture\n#let day-name(day) = [Day #day]\n',
    installed: false,
    update_available: false,
    frozen: false,
  },
]

async function routePackageCatalog(page: Page) {
  await page.route('**/api/bundles', route => route.fulfill({ json: CATALOG_BUNDLES }))
  await page.route('**/api/packages*', route => route.fulfill({
    json: { packages: [], total: 0, page: 1, per_page: 24, categories: [] },
  }))
}

test.describe('Library', () => {
  // Tests share the same module — must run serially to avoid overwrites
  test.describe.configure({ mode: 'serial' })
  test.afterAll(async () => {
    // Clean up test module if it exists (cookie-authed fetch via _helpers,
    // so it works outside a Playwright request context).
    await apiFetch(`/lib/${MODULE_NAME}`, { method: 'DELETE' }).catch(() => {})
  })

  test('create a new module via UI', async ({ page }) => {
    await page.goto('/_kanri/library')
    await expect(page.getByRole('heading', { name: 'Library' })).toBeVisible()

    // Open create form
    await page.getByRole('button', { name: 'New module' }).click()
    await page.getByPlaceholder('e.g. callout').fill(MODULE_NAME)
    await page.getByRole('button', { name: 'Create' }).click()

    // Verify it appears in the list
    await expect(page.getByText(`${MODULE_NAME}.typ`)).toBeVisible({ timeout: 5000 })
  })

  test('open module editor and verify content loads', async ({ page }) => {
    // Ensure module exists
    await page.request.put(`/api/lib/${MODULE_NAME}`, {
      data: { content: '#let test-fn() = [Test output]' },
    })

    await page.goto(`/_kanri/admin/library/${MODULE_NAME}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-content')).toContainText('test-fn')

    // Verify exports are detected (badge in toolbar, not the editor content)
    await expect(page.locator('.text-\\[10px\\]', { hasText: 'test-fn' })).toBeVisible()
  })

  test('edit and save module content', async ({ page }) => {
    await page.request.put(`/api/lib/${MODULE_NAME}`, {
      data: { content: '#let old-func() = [old]' },
    })

    await page.goto(`/_kanri/admin/library/${MODULE_NAME}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Clear and type new content
    const editor = page.locator('.cm-content')
    await editor.click()
    await page.keyboard.press('Control+a')
    await page.keyboard.type('#let new-func() = [new content]')

    // Save via Ctrl+S
    await page.keyboard.press('Control+s')
    await expect(page.getByText('saved')).toBeVisible({ timeout: 5000 })

    // Verify persistence by reloading
    await page.reload()
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-content')).toContainText('new-func')
  })

  test('delete module from library page', async ({ page }) => {
    // Create a module to delete
    await page.request.put(`/api/lib/to-delete`, {
      data: { content: '#let temp() = [temp]' },
    })

    await page.goto('/_kanri/library')
    await expect(page.getByText('to-delete.typ')).toBeVisible({ timeout: 5000 })

    // Click delete — accept the confirmation dialog
    page.once('dialog', dialog => dialog.accept())
    const row = page.locator('[data-module="to-delete"]')
    await row.getByRole('button', { name: 'Delete' }).click()

    await expect(page.getByText('to-delete.typ')).not.toBeVisible({ timeout: 5000 })
  })

  // --- Bundles & Packages ---

  test('browse tab shows bundles and search input', async ({ page }) => {
    await routePackageCatalog(page)
    await page.goto('/_kanri/library')
    await expect(page.getByRole('heading', { name: 'Library' })).toBeVisible()

    // Switch to Browse tab
    await page.getByRole('button', { name: 'Browse & install' }).click()

    // Recommended section loads
    await expect(page.getByText('Recommended for blogs')).toBeVisible({ timeout: 10_000 })

    // At least one bundle card is visible
    await expect(page.getByText('Note Me')).toBeVisible()

    // Typst Universe section with search input
    await expect(page.getByText('Typst Universe')).toBeVisible()
    await expect(page.getByPlaceholder('Search packages...')).toBeVisible()
  })

  test('install bundle through Browse tab UI', async ({ page }) => {
    await routePackageCatalog(page)
    // Ensure datify is not installed
    await page.request.delete(`/api/lib/datify`).catch(() => {})

    await page.goto('/_kanri/library')
    await expect(page.getByRole('heading', { name: 'Library' })).toBeVisible()

    // Switch to Browse tab
    await page.getByRole('button', { name: 'Browse & install' }).click()
    await expect(page.getByText('Recommended for blogs')).toBeVisible({ timeout: 10_000 })

    // Find the Datify card and install
    const datifyCard = page.locator('[data-bundle="datify"]')
    await datifyCard.getByRole('button', { name: 'Install' }).click()

    // Should show "Installed" after install
    await expect(datifyCard.getByText('Installed')).toBeVisible({ timeout: 5_000 })

    // Switch to My modules, then reload so the assertion reads the module
    // back from the real worker server rather than the page's optimistic list.
    await page.getByRole('button', { name: 'My modules' }).click()
    await page.reload()
    await expect(page.getByText('datify.typ')).toBeVisible()

    // Cleanup
    await page.request.delete(`/api/lib/datify`)
  })
})
