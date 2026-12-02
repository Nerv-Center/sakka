import { test, expect, type Page, type Locator } from './fixtures'
import { pickSearchSelect } from './helpers'

// NewPostModal auto-selects the space only when the user has exactly one
// writable space (NewPostModal.vue: `spaces.length === 1`). An admin sees every
// space, and a concurrent spec (e.g. notes-editor) can create another in the
// shared test DB — then the modal shows the space picker instead of
// auto-selecting. Select Example explicitly in that case so these
// dashboard-launched tests stay robust under the parallel suite.
async function ensureExampleSpace(page: Page, modal: Locator) {
  const picker = modal.getByRole('button', { name: 'Select space...' })
  const selected = modal.locator('button', { hasText: 'Example' }).first()
  await expect(picker.or(selected)).toBeVisible({ timeout: 5_000 })
  if (await picker.isVisible()) {
    await pickSearchSelect(page, 'Select space...', 'Example')
  }
  await expect(selected).toBeVisible()
}

test.describe('New Post Modal', () => {
  test('dashboard: select space + category then navigate to editor', async ({ page }) => {
    await page.goto('/_kanri/')
    await page.getByRole('button', { name: 'New post' }).click()

    // Modal is visible
    const modal = page.getByRole('dialog', { name: 'New post' })
    await expect(modal.getByRole('heading', { name: 'New post' })).toBeVisible()

    // Create button disabled initially (no category yet)
    const createBtn = modal.getByRole('button', { name: 'Create' })
    await expect(createBtn).toBeDisabled()

    // Ensure the Example space is selected (auto-selected when it is the only
    // writable space; otherwise pick it from the modal's space picker).
    await ensureExampleSpace(page, modal)

    // Wait for categories to load after selection
    await page.waitForTimeout(500)

    // Pick category — scaffold has "general"
    await pickSearchSelect(page, 'Select category...', 'General')

    // Now enabled
    await expect(createBtn).toBeEnabled()
    await createBtn.click()

    // Should navigate to the editor with space/category in the URL. The modal
    // pushes /editor/<space>/<cat>, which 301-redirects to the /write room,
    // and the visual editor names the new draft in the query.
    await expect(page).toHaveURL(/\/_kanri\/write\/example\/general\?draft=[0-9a-f-]{36}$/, { timeout: 5000 })

    // Verify the visual editor opened
    await expect(page.getByRole('textbox', { name: 'Document body' })).toBeVisible({ timeout: 5000 })
  })

  test('content page: pre-selects filtered space', { tag: '@smoke' }, async ({ page }) => {
    // /_kanri/posts 301-redirects to /admin/posts (the scope-aware PostsPanel
    // with no space scope). Its "New post" launcher carries a stable testid and
    // only renders once a writable space is picked in the filter bar.
    await page.goto('/_kanri/posts')
    await expect(page.getByText('Hello World')).toBeVisible()

    // Filter to "example" space via the filter bar
    await pickSearchSelect(page, 'All spaces', 'example')
    await page.waitForTimeout(300)

    // Open the New Post modal from the panel's launcher.
    await page.getByTestId('kanri-posts-new').click()
    const modal = page.getByRole('dialog', { name: 'New post' })
    await expect(modal.getByRole('heading', { name: 'New post' })).toBeVisible()

    // Space should be pre-selected — trigger shows "Example" not "Select space..."
    await expect(modal.locator('button', { hasText: 'Example' }).first()).toBeVisible()
  })

  test('escape closes modal', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/')
    await page.getByRole('button', { name: 'New post' }).click()
    await expect(page.getByRole('heading', { name: 'New post' })).toBeVisible()

    await page.keyboard.press('Escape')
    await expect(page.getByRole('heading', { name: 'New post' })).not.toBeVisible()
  })

  test('backdrop click closes modal', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/')
    await page.getByRole('button', { name: 'New post' }).click()
    await expect(page.getByRole('heading', { name: 'New post' })).toBeVisible()

    // Press and release on the backdrop, outside the dialog's box.
    await page.mouse.click(10, 10)
    await expect(page.getByRole('heading', { name: 'New post' })).not.toBeVisible()
  })

  test('cancel button closes modal', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/')
    await page.getByRole('button', { name: 'New post' }).click()
    await expect(page.getByRole('heading', { name: 'New post' })).toBeVisible()

    await page.getByRole('button', { name: 'Cancel' }).click()
    await expect(page.getByRole('heading', { name: 'New post' })).not.toBeVisible()
  })

  test('Escape in the new category field drops the field and keeps the modal', async ({ page }) => {
    await page.goto('/_kanri/')
    await page.getByRole('button', { name: 'New post' }).click()
    const modal = page.getByRole('dialog', { name: 'New post' })
    await ensureExampleSpace(page, modal)
    await modal.locator('button[title="New category"]').click()
    const nameInput = modal.locator('input[placeholder="Category name..."]')
    await nameInput.fill('typed-then-dropped')
    await nameInput.press('Escape')
    await expect(nameInput).toHaveCount(0)
    await expect(modal).toBeVisible()
  })

  test('inline category creation', async ({ page }) => {
    // Create a test category via the modal's inline creation
    await page.goto('/_kanri/')
    await page.getByRole('button', { name: 'New post' }).click()

    const modal = page.getByRole('dialog', { name: 'New post' })
    await expect(modal.getByRole('heading', { name: 'New post' })).toBeVisible()

    // Ensure the Example space is selected (auto-selected when it is the only
    // writable space; otherwise pick it from the modal's space picker).
    await ensureExampleSpace(page, modal)

    // Wait for categories to load after selection
    await expect(modal.locator('button[title="New category"]')).toBeVisible({ timeout: 5_000 })

    // Click the "+" button to show new category input
    await modal.locator('button[title="New category"]').click()

    // Fill in and create
    const nameInput = modal.locator('input[placeholder="Category name..."]')
    await expect(nameInput).toBeVisible()
    await nameInput.fill('e2e-modal-cat')
    await modal.getByRole('button', { name: 'Add' }).click()

    // Category should be auto-selected, Create button enabled
    const createBtn = modal.getByRole('button', { name: 'Create' })
    await expect(createBtn).toBeEnabled({ timeout: 3000 })
    await createBtn.click()

    // /editor/<space>/<cat> 301-redirects to the /write room, where the visual
    // editor names the new draft in the query.
    await expect(page).toHaveURL(/\/_kanri\/write\/example\/e2e-modal-cat\?draft=[0-9a-f-]{36}$/, { timeout: 5000 })

    // Verify category was persisted to the backend
    const catRes = await page.request.get(`/api/spaces/example/categories`)
    const cats = await catRes.json()
    expect(cats.some((c: { slug: string }) => c.slug === 'e2e-modal-cat')).toBe(true)

    // Cleanup: delete the category via authenticated request
    await page.request.delete(`/api/spaces/example/categories/e2e-modal-cat`)
  })
})
