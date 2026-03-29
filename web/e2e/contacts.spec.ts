import { test, expect } from '@playwright/test'

test.describe('Contacts Page', () => {
  test('navigates to contacts page', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/')
    await page.getByRole('link', { name: 'Contacts' }).click()
    await expect(page).toHaveURL(/\/_kanri\/contacts/)
    await expect(page.getByRole('heading', { name: 'Contacts' })).toBeVisible()
  })

  test('shows form fields', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/contacts')
    await expect(page.getByRole('heading', { name: 'Contacts' })).toBeVisible()

    // Page Title input
    await expect(page.getByPlaceholder('Contact').first()).toBeVisible()
    // URL Path input (monospace, inside the path field)
    await expect(page.locator('input.font-mono[placeholder="contact"]')).toBeVisible()
    // Bio input
    await expect(page.getByPlaceholder('Developer, writer, coffee addict.')).toBeVisible()
  })

  test('fills page title and saves', async ({ page }) => {
    await page.goto('/_kanri/contacts')
    await expect(page.getByRole('heading', { name: 'Contacts' })).toBeVisible()

    // Fill page title
    const titleInput = page.getByPlaceholder('Contact').first()
    await titleInput.clear()
    await titleInput.fill('My Links')

    // Save
    await page.getByRole('button', { name: 'Save & Build' }).click()
    await expect(page.getByRole('button', { name: 'Saved' })).toBeVisible()

    // Reload and verify persistence
    await page.reload()
    await expect(page.getByPlaceholder('Contact').first()).toHaveValue('My Links')

    // Restore original value
    await page.getByPlaceholder('Contact').first().clear()
    await page.getByPlaceholder('Contact').first().fill('Contact')
    await page.getByRole('button', { name: 'Save & Build' }).click()
    await expect(page.getByRole('button', { name: 'Saved' })).toBeVisible()
  })

  test('adds a contact link', async ({ page }) => {
    await page.goto('/_kanri/contacts')
    await expect(page.getByRole('heading', { name: 'Contacts' })).toBeVisible()

    // Wait for page to fully load — initial link row must be present
    const labelInputs = page.locator('input[placeholder="Label (e.g. GitHub, Email)"]')
    await expect(labelInputs.first()).toBeVisible()
    const rowsBefore = await labelInputs.count()

    // Add a new link
    await page.getByRole('button', { name: '+ Add link' }).click()

    // New row should appear
    await expect(labelInputs).toHaveCount(rowsBefore + 1)

    // Fill the new row
    await labelInputs.last().fill('GitHub')
    await page.locator('input[placeholder="https://..."]').last().fill('https://github.com/me')

    // Verify values stuck
    await expect(labelInputs.last()).toHaveValue('GitHub')
    await expect(page.locator('input[placeholder="https://..."]').last()).toHaveValue('https://github.com/me')
  })

  test('removes a contact link', async ({ page }) => {
    await page.goto('/_kanri/contacts')
    await expect(page.getByRole('heading', { name: 'Contacts' })).toBeVisible()

    // Add a link so there's something to remove
    await page.getByRole('button', { name: '+ Add link' }).click()
    const labelInputs = page.locator('input[placeholder="Label (e.g. GitHub, Email)"]')
    const countAfterAdd = await labelInputs.count()
    expect(countAfterAdd).toBeGreaterThan(0)

    // Fill it to distinguish from any blank default row
    await labelInputs.last().fill('Throwaway')

    // Remove the last link
    await page.locator('[title="Remove"]').last().click()

    // Row count should decrease (minimum 1 since removeLink re-adds an empty row)
    const countAfterRemove = await labelInputs.count()
    expect(countAfterRemove).toBeLessThan(countAfterAdd)
  })

  test('toggles navigation visibility', async ({ page }) => {
    await page.goto('/_kanri/contacts')
    await expect(page.getByRole('heading', { name: 'Contacts' })).toBeVisible()

    // The toggle is inside a flex row: <div class="flex items-center justify-between">
    // containing the label text and the ToggleSwitch as siblings.
    // Use the parent flex container that has both the text and the switch.
    const toggle = page.locator('.flex.items-center.justify-between', {
      hasText: 'Show in site navigation',
    }).locator('button[role="switch"]')
    await expect(toggle).toBeVisible()

    // Record initial state and click
    const initialChecked = await toggle.getAttribute('aria-checked')
    await toggle.click()

    // State should have flipped
    const newChecked = await toggle.getAttribute('aria-checked')
    expect(newChecked).not.toBe(initialChecked)

    // Click again to restore original state
    await toggle.click()
    await expect(toggle).toHaveAttribute('aria-checked', initialChecked!)
  })
})
