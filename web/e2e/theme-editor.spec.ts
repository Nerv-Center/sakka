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

    // All 9 CSS variables from the default theme should be listed (friendly labels)
    await expect(page.getByText('Background', { exact: true })).toBeVisible()
    await expect(page.getByText('Foreground', { exact: true })).toBeVisible()
    await expect(page.getByText('Accent', { exact: true })).toBeVisible()
    await expect(page.getByText('Muted Text')).toBeVisible()
    await expect(page.getByText('Border', { exact: true })).toBeVisible()
    await expect(page.getByText('Card Background')).toBeVisible()
    await expect(page.getByText('Max Width')).toBeVisible()
    await expect(page.getByText('Font Family')).toBeVisible()
    await expect(page.getByText('Background Image')).toBeVisible()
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

test.describe('Theme Editor - Scope Selector', () => {
  test('scope selector shows spaces using this theme', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    const scopeSelect = page.locator('[data-scope-selector]')
    await expect(scopeSelect).toBeVisible()
    await expect(scopeSelect).toContainText('Base Theme')
    await expect(scopeSelect).toContainText('Example')
  })

  test('switching to space mode shows override controls', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    // Switch to Example space
    const scopeSelect = page.locator('[data-scope-selector]')
    await scopeSelect.selectOption('example')

    // Should switch to Style Overrides heading
    await expect(page.getByText('Style Overrides')).toBeVisible()

    // URL should update
    await expect(page).toHaveURL(/\?space=example/)
  })

  test('query param loads directly in space mode', async ({ page }) => {
    await page.goto('/_admin/themes/default?space=example')

    await expect(page.getByText('Style Overrides')).toBeVisible()
    await expect(page.getByText('Background', { exact: true })).toBeVisible()
  })

  test('space mode shows all vars including font-family and bg-image', async ({ page }) => {
    await page.goto('/_admin/themes/default?space=example')
    await expect(page.getByText('Style Overrides')).toBeVisible()

    await expect(page.getByText('Font Family')).toBeVisible()
    await expect(page.getByText('Background Image')).toBeVisible()
  })

  test('space mode shows reset button after override', async ({ page }) => {
    await page.goto('/_admin/themes/default?space=example')
    await expect(page.getByText('Style Overrides')).toBeVisible()

    // Set an override
    const bgRow = page.locator('text=--bg').first().locator('../..')
    const bgInput = bgRow.locator('input[type="text"]')
    await bgInput.clear()
    await bgInput.fill('#ff0000')
    await bgInput.press('Enter')

    // Reset button should appear
    const resetBtn = bgRow.locator('button[title="Reset to theme default"]')
    await expect(resetBtn).toBeVisible()

    // Click reset
    await resetBtn.click()
    await expect(resetBtn).not.toBeVisible()
  })

  test('saving in space mode persists via space API', async ({ page }) => {
    await page.goto('/_admin/themes/default?space=example')
    await expect(page.getByText('Style Overrides')).toBeVisible()

    // Set bg override
    const bgRow = page.locator('text=--bg').first().locator('../..')
    const bgInput = bgRow.locator('input[type="text"]')
    await bgInput.clear()
    await bgInput.fill('#fff0f5')
    await bgInput.press('Enter')

    // Save
    const saveBtn = page.getByRole('button', { name: 'Save' })
    await expect(saveBtn).toBeEnabled()
    await saveBtn.click()

    await expect(page.getByText('Saved')).toBeVisible({ timeout: 10000 })

    // Verify via API
    const port = process.env.TEST_PORT || '4445'
    const res = await fetch(`http://localhost:${port}/api/spaces/example`)
    const data = await res.json()
    expect(data.style).toBeTruthy()
    expect(data.style.bg).toBe('#fff0f5')
  })

  test('switching back to base mode hides override controls', async ({ page }) => {
    await page.goto('/_admin/themes/default?space=example')
    await expect(page.getByText('Style Overrides')).toBeVisible()

    // Switch back to base
    const scopeSelect = page.locator('[data-scope-selector]')
    await scopeSelect.selectOption('')

    // Should show "Style" not "Style Overrides"
    await expect(page.getByText('Style Overrides')).not.toBeVisible()
  })
})

test.describe('Theme Editor - Image Variables', () => {
  test('bg-image variable shows Browse button in base mode', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    // Background Image row should have a Browse button instead of a text input
    await expect(page.getByText('Background Image')).toBeVisible()
    const bgImageRow = page.locator('text=--bg-image').locator('../..')
    await expect(bgImageRow.getByRole('button', { name: 'Browse' })).toBeVisible()
  })

  test('bg-image Browse button opens media picker modal', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    const bgImageRow = page.locator('text=--bg-image').locator('../..')
    await bgImageRow.getByRole('button', { name: 'Browse' }).click()

    // Media picker modal should appear
    await expect(page.getByRole('heading', { name: 'Select Image' })).toBeVisible()
  })

  test('media picker close button dismisses modal', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    const bgImageRow = page.locator('text=--bg-image').locator('../..')
    await bgImageRow.getByRole('button', { name: 'Browse' }).click()

    await expect(page.getByRole('heading', { name: 'Select Image' })).toBeVisible()

    // Close button (the X)
    await page.locator('.i-carbon-close').last().click()
    await expect(page.getByRole('heading', { name: 'Select Image' })).not.toBeVisible()
  })
})
