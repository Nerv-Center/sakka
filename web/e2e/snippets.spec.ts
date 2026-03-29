import { test, expect } from '@playwright/test'

const BASE_URL = `http://localhost:${process.env.TEST_PORT || 4445}`

function authHeaders(): Record<string, string> {
  try {
    const { readFileSync } = require('fs')
    const { join, dirname } = require('path')
    const { fileURLToPath } = require('url')
    const __dirname = dirname(fileURLToPath(import.meta.url))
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
  test.describe.configure({ mode: 'serial' })

  test.beforeEach(async () => {
    await clearSnippets()
  })

  test.afterAll(async () => {
    await clearSnippets()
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
