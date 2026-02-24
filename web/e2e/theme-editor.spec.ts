import { test, expect } from '@playwright/test'

const PICKER = '[data-color-picker]'

test.describe('Theme Editor', () => {
  test('themes page lists default theme', async ({ page }) => {
    await page.goto('/_admin/themes')
    await expect(page.getByRole('heading', { name: 'Themes' })).toBeVisible()
    await expect(page.getByText('default')).toBeVisible()
  })

  test('clicking theme card navigates to editor', async ({ page }) => {
    await page.goto('/_admin/themes')
    await page.getByRole('link', { name: 'default' }).click()
    await expect(page).toHaveURL(/\/_admin\/themes\/default/)
  })

  test('editor shows CSS variables from style.css', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    // All 7 CSS variables from the default theme should be listed
    await expect(page.getByText('bg', { exact: true })).toBeVisible()
    await expect(page.getByText('fg', { exact: true })).toBeVisible()
    await expect(page.getByText('accent')).toBeVisible()
    await expect(page.getByText('muted')).toBeVisible()
    await expect(page.getByText('border', { exact: true })).toBeVisible()
    await expect(page.getByText('card-bg')).toBeVisible()
    await expect(page.getByText('max-width')).toBeVisible()
  })

  test('color swatch opens picker on click', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    // Click the first color swatch (bg)
    const swatches = page.locator('button[style*="background-color"]')
    await swatches.first().click()

    // Picker popover should be visible
    await expect(page.locator(PICKER)).toBeVisible()
  })

  test('color picker stays open while interacting', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    // Open picker
    const swatches = page.locator('button[style*="background-color"]')
    await swatches.first().click()
    await expect(page.locator(PICKER)).toBeVisible()

    // Click inside the picker — should stay open
    await page.locator(PICKER).click()
    await expect(page.locator(PICKER)).toBeVisible()
  })

  test('color picker closes on outside click', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    // Open picker
    const swatches = page.locator('button[style*="background-color"]')
    await swatches.first().click()
    await expect(page.locator(PICKER)).toBeVisible()

    // Click outside (on the preview pane header)
    await page.getByText('Preview').click()
    await expect(page.locator(PICKER)).not.toBeVisible()
  })

  test('changing color in picker marks as unsaved', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    // No unsaved indicator initially
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    // Open accent picker (3rd color swatch)
    const swatches = page.locator('button[style*="background-color"]')
    await swatches.nth(2).click()
    await expect(page.locator(PICKER)).toBeVisible()

    // Change the Red channel value
    const redInput = page.locator(PICKER).getByLabel('Red')
    await redInput.fill('128')
    await redInput.press('Tab')

    // Should show unsaved
    await expect(page.getByText('Unsaved changes')).toBeVisible()
  })

  test('typing hex in text input marks as unsaved', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    // Find the accent row's hex text input (contains #2563eb)
    const accentInput = page.locator('input[type="text"]').filter({ hasText: '' }).nth(2)
    await accentInput.clear()
    await accentInput.fill('#ff0000')
    await accentInput.press('Enter')

    // Should show unsaved
    await expect(page.getByText('Unsaved changes')).toBeVisible()
  })

  test('back button returns to themes list', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    await page.getByRole('button', { name: 'Themes' }).click()
    await expect(page).toHaveURL(/\/_admin\/themes$/)
  })

  test('preview iframe loads a page', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    const iframe = page.locator('iframe')
    await expect(iframe).toBeVisible()

    const src = await iframe.getAttribute('src')
    expect(src).toBeTruthy()
  })

  test('save button is disabled when no changes', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    const saveBtn = page.getByRole('button', { name: 'Save' })
    await expect(saveBtn).toBeDisabled()
  })
})
