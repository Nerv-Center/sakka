import { test, expect } from '@playwright/test'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`
const SLUG = 'quick-edit-test'

// Create a dedicated test post before each test to avoid parallel conflicts
test.beforeEach(async () => {
  // Ensure the post exists with a known state
  await fetch(`${API}/spaces/example/general/posts/${SLUG}`, { method: 'DELETE' })
  await fetch(`${API}/spaces/example/general/posts`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      title: 'Quick Edit Test',
      body: '= Quick Edit\n\nTest content.',
      tags: ['test-tag'],
      draft: false,
    }),
  })
})

test.afterEach(async () => {
  await fetch(`${API}/spaces/example/general/posts/${SLUG}`, { method: 'DELETE' })
})

/** Find the table row containing our test post and click its Quick edit button */
async function openQuickEdit(page: import('@playwright/test').Page) {
  await page.goto('/_kanri/posts')
  await expect(page.getByText('Quick Edit Test')).toBeVisible({ timeout: 5000 })

  // Find the row containing our post title, then click its pencil button
  const row = page.locator('tr', { has: page.getByText('Quick Edit Test', { exact: true }) })
  await row.locator('button[title="Quick edit"]').click()
}

/** Find the title input inside the quick-edit row (label + input are siblings in a flex column) */
function quickEditTitleInput(page: import('@playwright/test').Page) {
  return page.locator('div:has(> label:text-is("Title")) > input')
}

test.describe('Quick Edit', () => {
  test('pencil icon opens inline edit row', async ({ page }) => {
    await openQuickEdit(page)

    // Edit row should appear with title input pre-filled
    const titleInput = quickEditTitleInput(page)
    await expect(titleInput).toHaveValue('Quick Edit Test')

    // Should show Save and Cancel buttons
    await expect(page.getByRole('button', { name: 'Save' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Cancel' })).toBeVisible()

    // Should show "Open full editor" link
    await expect(page.getByText('Open full editor')).toBeVisible()
  })

  test('edit title and save persists the change', async ({ page }) => {
    await openQuickEdit(page)

    // Change the title
    const titleInput = quickEditTitleInput(page)
    await expect(titleInput).toBeVisible()
    await titleInput.clear()
    await titleInput.fill('Quick Edit Updated')

    // Save
    await page.getByRole('button', { name: 'Save' }).click()

    // Edit row should close, table should show new title
    await expect(page.getByRole('button', { name: 'Save' })).not.toBeVisible({ timeout: 5000 })
    await expect(page.getByText('Quick Edit Updated')).toBeVisible()

    // Verify via API that title persisted
    const res = await fetch(`${API}/spaces/example/general/posts/${SLUG}`)
    const data = await res.json()
    expect(data.title).toBe('Quick Edit Updated')
  })

  test('toggle draft status and save persists', async ({ page }) => {
    // Verify initial state is published (not draft)
    const res0 = await fetch(`${API}/spaces/example/general/posts/${SLUG}`)
    const data0 = await res0.json()
    expect(data0.draft).toBe(false)

    await openQuickEdit(page)

    // Toggle draft — ToggleSwitch renders button[role="switch"] next to a "Draft" label
    const draftToggle = page.locator('div:has(> label:text-is("Draft")) > button[role="switch"]')
    await draftToggle.click()

    // Save
    await page.getByRole('button', { name: 'Save' }).click()

    // Wait for the status badge in the table row to update (proves API round-trip completed)
    const row = page.locator('tr', { has: page.getByText('Quick Edit Test', { exact: true }) })
    await expect(row.getByText('Draft')).toBeVisible({ timeout: 5000 })

    // Verify via API
    const res = await fetch(`${API}/spaces/example/general/posts/${SLUG}`)
    const data = await res.json()
    expect(data.draft).toBe(true)
  })

  test('cancel closes edit row without saving', async ({ page }) => {
    await openQuickEdit(page)

    // Modify title
    const titleInput = quickEditTitleInput(page)
    await titleInput.clear()
    await titleInput.fill('Should Not Save')

    // Cancel
    await page.getByRole('button', { name: 'Cancel' }).click()

    // Edit row should close
    await expect(page.getByRole('button', { name: 'Cancel' })).not.toBeVisible()

    // Table should still show original title
    await expect(page.getByText('Quick Edit Test')).toBeVisible()
    await expect(page.getByText('Should Not Save')).not.toBeVisible()
  })

  test('escape key closes edit row', async ({ page }) => {
    await openQuickEdit(page)
    await expect(page.getByRole('button', { name: 'Save' })).toBeVisible()

    // Press Escape — the QuickEditRow listens on document keydown
    await page.keyboard.press('Escape')

    // Edit row should close
    await expect(page.getByRole('button', { name: 'Save' })).not.toBeVisible({ timeout: 10_000 })
  })

  test('open full editor link navigates to editor', async ({ page }) => {
    await openQuickEdit(page)

    // Click "Open full editor" link
    await page.getByText('Open full editor').click()

    await expect(page).toHaveURL(new RegExp(`/_kanri/editor/example/general/${SLUG}`))
  })
})
