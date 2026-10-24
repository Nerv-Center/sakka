import { test, expect, type Page } from './fixtures'

// The block page editor saves only the current mode's content and writes
// straight to the live site, so a mode switch or a route change must not drop
// content without asking. Each test reads the result back after a reload.
const BLOCKS = [{ type: 'text', heading: 'Welcome', body: '<p>Hello</p>' }]

async function seedBlockPage(page: Page, slug: string, title = 'Guarded page') {
  await page.request.delete(`/api/admin/pages/${slug}`).catch(() => {})
  const created = await page.request.post('/api/admin/pages', { data: { slug, title, template: 'blank-block' } })
  expect(created.ok()).toBe(true)
  const filled = await page.request.put(`/api/admin/pages/${slug}`, {
    data: { title, mode: 'block', body: BLOCKS, layout: 'default', in_nav: false, nav_order: 0 },
  })
  expect(filled.ok()).toBe(true)
}

async function openEditor(page: Page, slug: string) {
  await page.goto(`/_kanri/admin/pages/${slug}`)
  await expect(page.getByPlaceholder('Page title')).not.toHaveValue('')
}

const modeSelect = (page: Page) => page.getByTestId('page-settings').locator('select').first()
const saveAndBuild = (page: Page) => page.locator('.legacy-page-editor').getByRole('button', { name: 'Save & Build', exact: true })

test('switching a block page to code asks first, and the confirmed switch persists', async ({ page }) => {
  const slug = `e2e-mode-switch-${Date.now()}`
  await seedBlockPage(page, slug)
  try {
    await openEditor(page, slug)
    const heading = page.getByPlaceholder('Heading (optional)')
    await expect(heading).toHaveValue('Welcome')

    // Cancel keeps block mode and the blocks.
    await modeSelect(page).selectOption('code')
    const dialog = page.getByRole('dialog', { name: 'Switch to code?' })
    await expect(dialog).toBeVisible()
    await expect(dialog).toContainText("The page's blocks will be removed.")
    await dialog.getByRole('button', { name: 'Cancel', exact: true }).click()
    await expect(dialog).toBeHidden()
    await expect(modeSelect(page)).toHaveValue('block')
    await expect(heading).toHaveValue('Welcome')

    // Confirming switches to an empty code editor.
    await modeSelect(page).selectOption('code')
    await dialog.getByRole('button', { name: 'Switch to code', exact: true }).click()
    await expect(modeSelect(page)).toHaveValue('code')
    const code = page.locator('textarea[placeholder*="DOCTYPE"]')
    await expect(code).toHaveValue('')
    await expect(heading).toHaveCount(0)

    await code.fill('<main><p>Code body</p></main>')
    await saveAndBuild(page).click()
    await expect(page.getByRole('button', { name: 'Saved', exact: true })).toBeVisible({ timeout: 30_000 })

    await page.reload()
    await expect(modeSelect(page)).toHaveValue('code')
    await expect(page.locator('textarea[placeholder*="DOCTYPE"]')).toHaveValue('<main><p>Code body</p></main>')
  } finally {
    await page.request.delete(`/api/admin/pages/${slug}`)
  }
})

test('leaving the block page editor with unsaved edits asks first', async ({ page }) => {
  const slug = `e2e-leave-guard-${Date.now()}`
  await seedBlockPage(page, slug, 'Old title')
  try {
    await openEditor(page, slug)
    const title = page.getByPlaceholder('Page title')
    const back = page.getByRole('link', { name: 'Back to pages', exact: true })
    const dialog = page.getByRole('dialog', { name: 'Leave without saving?' })
    const editorUrl = new RegExp(`/_kanri/admin/pages/${slug}$`)

    // Stay keeps the editor and the edit.
    await title.fill('New title')
    await back.click()
    await expect(dialog).toBeVisible()
    await expect(dialog.locator('button:visible')).toHaveText(['', 'Stay', 'Discard', 'Save & Build'])
    await dialog.getByRole('button', { name: 'Stay', exact: true }).click()
    await expect(dialog).toBeHidden()
    await expect(page).toHaveURL(editorUrl)
    await expect(title).toHaveValue('New title')

    // Discard leaves without saving.
    await back.click()
    await dialog.getByRole('button', { name: 'Discard', exact: true }).click()
    await expect(page).not.toHaveURL(editorUrl)
    await openEditor(page, slug)
    await expect(title).toHaveValue('Old title')

    // Save & Build saves, then leaves.
    await title.fill('Saved title')
    await back.click()
    await dialog.getByRole('button', { name: 'Save & Build', exact: true }).click()
    await expect(page).not.toHaveURL(editorUrl, { timeout: 30_000 })
    await openEditor(page, slug)
    await expect(title).toHaveValue('Saved title')

    // Without edits, leaving does not ask.
    await back.click()
    await expect(page).not.toHaveURL(editorUrl)
    await expect(dialog).toHaveCount(0)
  } finally {
    await page.request.delete(`/api/admin/pages/${slug}`)
  }
})
