import { test, expect } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'

const __filename = fileURLToPath(import.meta.url)
const __dirname = dirname(__filename)

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`
const MODULE_NAME = 'e2e-test-module'

function adminToken(): string {
  const state = JSON.parse(
    readFileSync(join(__dirname, '.auth', 'state.json'), 'utf-8'),
  )
  const origin = state.origins?.find((o: { origin: string }) => o.origin.includes('localhost'))
  const entry = origin?.localStorage?.find((e: { name: string }) => e.name === 'sakka_token')
  if (!entry) throw new Error('No sakka_token found in auth state')
  return entry.value as string
}

async function adminDelete(path: string) {
  await fetch(`${API}${path}`, {
    method: 'DELETE',
    headers: { Authorization: `Bearer ${adminToken()}` },
  }).catch(() => {})
}

test.describe('Library', () => {
  // Tests share the same module — must run serially to avoid overwrites
  test.describe.configure({ mode: 'serial' })
  test.afterAll(async () => {
    // Clean up test module if it exists (use Node.js fetch to avoid disposed context)
    await adminDelete(`/lib/${MODULE_NAME}`)
  })

  test('create a new module via UI', async ({ page }) => {
    await page.goto('/_kanri/library')
    await expect(page.getByRole('heading', { name: 'Library' })).toBeVisible()

    // Open create form
    await page.getByRole('button', { name: 'New Module' }).click()
    await page.getByPlaceholder('e.g. callout').fill(MODULE_NAME)
    await page.getByRole('button', { name: 'Create' }).click()

    // Verify it appears in the list
    await expect(page.getByText(`${MODULE_NAME}.typ`)).toBeVisible({ timeout: 5000 })
  })

  test('open module editor and verify content loads', async ({ page }) => {
    // Ensure module exists
    await page.request.put(`${API}/lib/${MODULE_NAME}`, {
      data: { content: '#let test-fn() = [Test output]' },
    })

    await page.goto(`/_kanri/library/${MODULE_NAME}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-content')).toContainText('test-fn')

    // Verify exports are detected (badge in toolbar, not the editor content)
    await expect(page.locator('.text-\\[10px\\]', { hasText: 'test-fn' })).toBeVisible()
  })

  test('edit and save module content', async ({ page }) => {
    await page.request.put(`${API}/lib/${MODULE_NAME}`, {
      data: { content: '#let old-func() = [old]' },
    })

    await page.goto(`/_kanri/library/${MODULE_NAME}`)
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
    await page.request.put(`${API}/lib/to-delete`, {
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
    await page.goto('/_kanri/library')
    await expect(page.getByRole('heading', { name: 'Library' })).toBeVisible()

    // Switch to Browse tab
    await page.getByRole('button', { name: 'Browse & Install' }).click()

    // Recommended section loads
    await expect(page.getByText('Recommended for Blogs')).toBeVisible({ timeout: 10_000 })

    // At least one bundle card is visible
    await expect(page.getByText('Note Me')).toBeVisible()

    // Typst Universe section with search input
    await expect(page.getByText('Typst Universe')).toBeVisible()
    await expect(page.getByPlaceholder('Search packages...')).toBeVisible()
  })

  test('install bundle through Browse tab UI', async ({ page }) => {
    // Ensure datify is not installed
    await page.request.delete(`${API}/lib/datify`).catch(() => {})

    await page.goto('/_kanri/library')
    await expect(page.getByRole('heading', { name: 'Library' })).toBeVisible()

    // Switch to Browse tab
    await page.getByRole('button', { name: 'Browse & Install' }).click()
    await expect(page.getByText('Recommended for Blogs')).toBeVisible({ timeout: 10_000 })

    // Find the Datify card and install
    const datifyCard = page.locator('[data-bundle="datify"]')
    await datifyCard.getByRole('button', { name: 'Install' }).click()

    // Should show "Installed" after install
    await expect(datifyCard.getByText('Installed')).toBeVisible({ timeout: 5_000 })

    // Switch to My Modules — datify should appear
    await page.getByRole('button', { name: 'My Modules' }).click()
    await expect(page.getByText('datify.typ')).toBeVisible()

    // Cleanup
    await page.request.delete(`${API}/lib/datify`)
  })
})
