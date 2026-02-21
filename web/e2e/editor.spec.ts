import { test, expect } from '@playwright/test'

test.describe('Editor', () => {
  test('loads existing post', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    // Title should be populated
    const titleInput = page.locator('input[placeholder="Post title"]')
    await expect(titleInput).toHaveValue('Hello World', { timeout: 10_000 })
    // CodeMirror editor should be present
    await expect(page.locator('.cm-editor')).toBeVisible()
  })

  test('create, edit, and delete a post', async ({ page }) => {
    // 1. Navigate to new post
    await page.goto('/_admin/editor')
    // Back link in toolbar — use the specific button in main content area
    await expect(page.locator('main button:has-text("Content")')).toBeVisible()

    // 2. Fill in the form
    const titleInput = page.locator('input[placeholder="Post title"]')
    await titleInput.fill('E2E Test Post')

    // Select subblog and category (selects inside <main>, not sidebar)
    const subblogSelect = page.locator('main select').first()
    await subblogSelect.selectOption('example')
    // Wait for categories to load
    const categorySelect = page.locator('main select').nth(1)
    await expect(categorySelect).toBeEnabled({ timeout: 5000 })
    await categorySelect.selectOption('general')

    // Type in CodeMirror
    const editor = page.locator('.cm-content')
    await editor.click()
    await editor.pressSequentially('= E2E Test\n\nThis is a test post.', { delay: 10 })

    // 3. Save
    await page.getByRole('button', { name: 'Save' }).click()

    // Should redirect to edit URL
    await expect(page).toHaveURL(/\/_admin\/editor\/example\/general\/e2e-test-post/, { timeout: 10_000 })
    await expect(page.getByText('Saved')).toBeVisible()

    // 4. Edit the title
    await titleInput.clear()
    await titleInput.fill('E2E Test Post Updated')
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByText('Saved')).toBeVisible()

    // 5. Delete — set up dialog handler before clicking
    page.once('dialog', dialog => dialog.accept())
    await page.getByRole('button', { name: 'Delete' }).click()

    // Should navigate back to content
    await expect(page).toHaveURL(/\/_admin\/content/, { timeout: 5000 })
  })

  test('preview toggle shows preview pane', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    // Wait for editor to load
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Toggle preview on
    await page.getByRole('button', { name: 'Preview' }).click()

    // Preview pane should appear (the editor splits into two halves via v-html div)
    await expect(page.locator('.w-1\\/2')).toBeVisible({ timeout: 10_000 })
  })

  test('draft toggle switches state', async ({ page }) => {
    await page.goto('/_admin/editor/example/general/hello-world')
    // Find the draft toggle button
    const toggle = page.getByRole('button', { name: /Draft|Published/ })
    await expect(toggle).toBeVisible({ timeout: 10_000 })
    const initialText = await toggle.textContent()

    await toggle.click()
    const newText = await toggle.textContent()
    expect(newText).not.toBe(initialText)
  })
})
