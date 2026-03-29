import { test, expect } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'

const __dirname = dirname(fileURLToPath(import.meta.url))
const BASE_URL = `http://localhost:${process.env.TEST_PORT || 4445}`

function authHeaders(): Record<string, string> {
  try {
    const state = JSON.parse(readFileSync(join(__dirname, '.auth', 'state.json'), 'utf-8'))
    const token = state.origins?.[0]?.localStorage?.find((e: { name: string }) => e.name === 'sakka_token')?.value
    return {
      'Content-Type': 'application/json',
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
    }
  } catch {
    return { 'Content-Type': 'application/json' }
  }
}

/** Reset snippets to empty via API so each test starts clean. */
async function clearSnippets() {
  await fetch(`${BASE_URL}/api/settings`, {
    method: 'PUT',
    headers: authHeaders(),
    body: JSON.stringify({ custom_snippets: '[]' }),
  })
}

/** Inject snippets directly via API for tests that need pre-existing data. */
async function seedSnippets(snippets: Array<{
  name: string
  type: 'css' | 'js'
  code: string
}>) {
  const payload = snippets.map((s, i) => ({
    id: crypto.randomUUID(),
    name: s.name,
    type: s.type,
    code: s.code,
    enabled: true,
    sort_order: i,
  }))
  await fetch(`${BASE_URL}/api/settings`, {
    method: 'PUT',
    headers: authHeaders(),
    body: JSON.stringify({ custom_snippets: JSON.stringify(payload) }),
  })
}

test.describe('Snippets Page', () => {
  // Run serially — all tests share a single server's settings state
  test.describe.configure({ mode: 'serial' })

  test.beforeEach(async () => {
    await clearSnippets()
  })

  test.afterAll(async () => {
    await clearSnippets()
  })

  test('navigates to snippets page', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/')
    await page.getByRole('link', { name: 'Snippets' }).click()
    await page.waitForURL('**/snippets')
    await expect(page.getByRole('heading', { name: 'Snippets' })).toBeVisible()
  })

  test('shows empty state when no snippets exist', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/snippets')
    await expect(page.getByRole('heading', { name: 'Snippets' })).toBeVisible()
    // On the All tab, empty text is "No snippets yet"
    await expect(page.getByText(/No\s.*snippets yet/)).toBeVisible()
    await expect(page.getByText('Add custom CSS or JavaScript')).toBeVisible()
  })

  test('creates a CSS snippet', async ({ page }) => {
    await page.goto('/_kanri/snippets')
    await expect(page.getByRole('heading', { name: 'Snippets' })).toBeVisible()

    // Switch to CSS tab so the add button says "Add CSS snippet"
    await page.getByRole('button', { name: 'CSS' }).click()

    // Click the dashed add button
    await page.getByRole('button', { name: /Add CSS snippet/ }).click()

    // Editor modal should open
    const modal = page.locator('.fixed.inset-0')
    await expect(modal.getByText('Edit Snippet')).toBeVisible()

    // Fill in name and code
    await modal.getByPlaceholder('Snippet name...').fill('test-styles')
    await modal.locator('textarea').fill('body { color: red; }')

    // Save the editor modal
    await modal.getByRole('button', { name: 'Save' }).click()

    // Snippet should appear in the list
    await expect(page.getByText('test-styles')).toBeVisible()

    // Persist via Save & Build and wait for the API round-trip
    const saveDone = page.waitForResponse(r => r.url().includes('/api/settings') && r.request().method() === 'PUT')
    await page.getByRole('button', { name: 'Save & Build' }).click()
    await saveDone

    // Verify persistence: reload and check the snippet is still there
    await page.reload()
    await expect(page.getByText('test-styles')).toBeVisible()
  })

  test('creates a JS snippet', async ({ page }) => {
    await page.goto('/_kanri/snippets')
    await expect(page.getByRole('heading', { name: 'Snippets' })).toBeVisible()

    // Switch to JS tab so the add button says "Add JS snippet"
    await page.getByRole('button', { name: 'JS' }).click()

    // Click the dashed add button
    await page.getByRole('button', { name: /Add JS snippet/ }).click()

    // Editor modal should open
    const modal = page.locator('.fixed.inset-0')
    await expect(modal.getByText('Edit Snippet')).toBeVisible()

    // Fill in name and code
    await modal.getByPlaceholder('Snippet name...').fill('test-script')
    await modal.locator('textarea').fill('console.log("hello")')

    // Type selector should show JS since we were on the JS tab
    await expect(modal.locator('select')).toHaveValue('js')

    // Save the editor modal
    await modal.getByRole('button', { name: 'Save' }).click()

    // Snippet should appear in the list
    await expect(page.getByText('test-script')).toBeVisible()

    // Persist via Save & Build and wait for the API round-trip
    const saveDone = page.waitForResponse(r => r.url().includes('/api/settings') && r.request().method() === 'PUT')
    await page.getByRole('button', { name: 'Save & Build' }).click()
    await saveDone

    // Verify persistence: reload and check the snippet is still there
    await page.reload()
    await expect(page.getByText('test-script')).toBeVisible()
  })

  test('filter tabs work', async ({ page }) => {
    // Seed one CSS and one JS snippet
    await seedSnippets([
      { name: 'my-styles', type: 'css', code: 'body {}' },
      { name: 'my-script', type: 'js', code: 'void 0' },
    ])

    await page.goto('/_kanri/snippets')
    await expect(page.getByRole('heading', { name: 'Snippets' })).toBeVisible()

    // All tab: both visible
    await expect(page.getByText('my-styles')).toBeVisible()
    await expect(page.getByText('my-script')).toBeVisible()

    // CSS tab: only CSS visible
    await page.getByRole('button', { name: 'CSS' }).click()
    await expect(page.getByText('my-styles')).toBeVisible()
    await expect(page.getByText('my-script')).not.toBeVisible()

    // JS tab: only JS visible
    await page.getByRole('button', { name: 'JS' }).click()
    await expect(page.getByText('my-script')).toBeVisible()
    await expect(page.getByText('my-styles')).not.toBeVisible()

    // Back to All: both visible again
    await page.getByRole('button', { name: 'All' }).click()
    await expect(page.getByText('my-styles')).toBeVisible()
    await expect(page.getByText('my-script')).toBeVisible()
  })

  test('filter tabs show correct counts', async ({ page }) => {
    await seedSnippets([
      { name: 'alpha', type: 'css', code: '.a {}' },
      { name: 'beta', type: 'css', code: '.b {}' },
      { name: 'gamma', type: 'js', code: 'void 0' },
    ])

    await page.goto('/_kanri/snippets')
    await expect(page.getByRole('heading', { name: 'Snippets' })).toBeVisible()

    // All tab shows total count (3)
    const allTab = page.getByRole('button', { name: 'All' })
    await expect(allTab.locator('span')).toContainText('3')

    // CSS tab shows 2
    const cssTab = page.getByRole('button', { name: 'CSS' })
    await expect(cssTab.locator('span')).toContainText('2')

    // JS tab shows 1
    const jsTab = page.getByRole('button', { name: 'JS' })
    await expect(jsTab.locator('span')).toContainText('1')
  })

  test('duplicates a snippet', async ({ page }) => {
    await seedSnippets([
      { name: 'original', type: 'css', code: '.x { color: blue; }' },
    ])

    await page.goto('/_kanri/snippets')
    await expect(page.getByText('original')).toBeVisible()

    // Click duplicate button
    await page.getByTitle('Duplicate').click()

    // Both original and copy should be visible
    await expect(page.getByText('original (copy)')).toBeVisible()
    await expect(page.getByText('original').first()).toBeVisible()

    // All tab count should now be 2
    const allTab = page.getByRole('button', { name: 'All' })
    await expect(allTab.locator('span')).toContainText('2')
  })

  test('deletes a snippet', async ({ page }) => {
    await seedSnippets([
      { name: 'to-delete', type: 'css', code: '.gone {}' },
    ])

    await page.goto('/_kanri/snippets')
    await expect(page.getByText('to-delete')).toBeVisible()

    // Click delete button
    await page.getByTitle('Delete').click()

    // Snippet should be gone, empty state should show
    await expect(page.getByText('to-delete')).not.toBeVisible()
    await expect(page.getByText('No snippets yet')).toBeVisible()
  })

  test('edits an existing snippet', async ({ page }) => {
    await seedSnippets([
      { name: 'old-name', type: 'css', code: '.old {}' },
    ])

    await page.goto('/_kanri/snippets')
    await expect(page.getByText('old-name')).toBeVisible()

    // Click the snippet row to open editor
    await page.getByText('old-name').click()

    // Editor modal should open with pre-filled values
    const modal = page.locator('.fixed.inset-0')
    await expect(modal.getByText('Edit Snippet')).toBeVisible()
    await expect(modal.getByPlaceholder('Snippet name...')).toHaveValue('old-name')

    // Change the name
    await modal.getByPlaceholder('Snippet name...').clear()
    await modal.getByPlaceholder('Snippet name...').fill('new-name')

    // Save the editor modal
    await modal.getByRole('button', { name: 'Save' }).click()

    // New name should appear, old name should be gone
    await expect(page.getByText('new-name')).toBeVisible()
    await expect(page.getByText('old-name')).not.toBeVisible()

    // Persist and verify round-trip
    const saveDone = page.waitForResponse(r => r.url().includes('/api/settings') && r.request().method() === 'PUT')
    await page.getByRole('button', { name: 'Save & Build' }).click()
    await saveDone

    await page.reload()
    await expect(page.getByText('new-name')).toBeVisible()
    await expect(page.getByText('old-name')).not.toBeVisible()
  })

  test('empty state reflects active filter', async ({ page }) => {
    await page.goto('/_kanri/snippets')
    await expect(page.getByText('No snippets yet')).toBeVisible()

    // Switch to CSS filter
    await page.getByRole('button', { name: 'CSS' }).click()
    await expect(page.getByText('No CSS snippets yet')).toBeVisible()

    // Switch to JS filter
    await page.getByRole('button', { name: 'JS' }).click()
    await expect(page.getByText('No JS snippets yet')).toBeVisible()
  })

  test('cancel discards unsaved editor changes', async ({ page }) => {
    await seedSnippets([
      { name: 'keep-me', type: 'css', code: '.keep {}' },
    ])

    await page.goto('/_kanri/snippets')
    await expect(page.getByText('keep-me')).toBeVisible()

    // Open editor and change name
    await page.getByText('keep-me').click()
    const modal = page.locator('.fixed.inset-0')
    await modal.getByPlaceholder('Snippet name...').clear()
    await modal.getByPlaceholder('Snippet name...').fill('changed-name')

    // Cancel instead of saving
    await modal.getByRole('button', { name: 'Cancel' }).click()

    // Original name should still be there
    await expect(page.getByText('keep-me')).toBeVisible()
    await expect(page.getByText('changed-name')).not.toBeVisible()
  })
})
