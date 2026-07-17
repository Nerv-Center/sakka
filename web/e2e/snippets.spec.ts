import { test, expect } from './fixtures'
import { apiFetch } from './_helpers'

/** Reset snippets to empty via the scoped instance settings API so each test
 *  starts clean. `site.custom_snippets` is the manifest key the legacy
 *  `custom_snippets` field maps onto. */
async function clearSnippets() {
  await apiFetch('/settings/instance', {
    method: 'PATCH',
    body: JSON.stringify({ 'site.custom_snippets': '[]' }),
  })
}

/** Inject snippets directly via the scoped instance settings API for tests
 *  that need pre-existing data. */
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
  await apiFetch('/settings/instance', {
    method: 'PATCH',
    body: JSON.stringify({ 'site.custom_snippets': JSON.stringify(payload) }),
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
    // Seed two CSS snippets. The test instance runs with allow_custom_js=false,
    // so the settings API strips any JS snippet before persisting it — seeding a
    // JS row here would never survive. CSS rows are enough to exercise the
    // type filter in both directions: a CSS snippet shows under All + CSS and
    // is hidden under JS.
    await seedSnippets([
      { name: 'my-styles', type: 'css', code: 'body {}' },
      { name: 'more-styles', type: 'css', code: '.x {}' },
    ])

    await page.goto('/_kanri/snippets')
    await expect(page.getByRole('heading', { name: 'Snippets' })).toBeVisible()

    // Scope the type tabs to the snippets content: the shell rail also has an
    // "All" item, so an unscoped getByRole('button', { name: 'All' }) is
    // ambiguous. The tab row is the flex/border-b container holding them.
    const tabBar = page.locator('div.flex.border-b').filter({
      has: page.getByRole('button', { name: /^CSS/ }),
    })

    // All tab: both CSS snippets visible
    await expect(page.getByText('my-styles')).toBeVisible()
    await expect(page.getByText('more-styles')).toBeVisible()

    // CSS tab: both still visible
    await tabBar.getByRole('button', { name: /^CSS/ }).click()
    await expect(page.getByText('my-styles')).toBeVisible()
    await expect(page.getByText('more-styles')).toBeVisible()

    // JS tab: CSS snippets filtered out, empty-state shown
    await tabBar.getByRole('button', { name: /^JS/ }).click()
    await expect(page.getByText('my-styles')).not.toBeVisible()
    await expect(page.getByText('more-styles')).not.toBeVisible()
    await expect(page.getByText(/No JS snippets yet/)).toBeVisible()

    // Back to All: both visible again
    await tabBar.getByRole('button', { name: /^All/ }).click()
    await expect(page.getByText('my-styles')).toBeVisible()
    await expect(page.getByText('more-styles')).toBeVisible()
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
