import { test, expect } from '@playwright/test'

const PICKER = '[data-color-picker]'

test.describe('Theme Editor - Default (read-only)', () => {
  test('themes page lists default theme with built-in label', async ({ page }) => {
    await page.goto('/_admin/themes')
    await expect(page.getByRole('heading', { name: 'Themes' })).toBeVisible()
    await expect(page.getByText('default')).toBeVisible()
    await expect(page.getByText('built-in')).toBeVisible()
  })

  test('clicking theme card navigates to editor', async ({ page }) => {
    await page.goto('/_admin/themes')
    await page.getByRole('link', { name: 'default' }).click()
    await expect(page).toHaveURL(/\/_admin\/themes\/default/)
  })

  test('default theme shows read-only banner', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Default theme is read-only')).toBeVisible()
    await expect(page.getByText('Built-in')).toBeVisible()
  })

  test('default theme has no Save button', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()
    await expect(page.getByRole('button', { name: 'Save' })).not.toBeVisible()
  })

  test('default theme inputs are disabled', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    // Text inputs should be disabled
    const inputs = page.locator('input[type="text"]')
    const count = await inputs.count()
    expect(count).toBeGreaterThan(0)
    for (let i = 0; i < count; i++) {
      await expect(inputs.nth(i)).toBeDisabled()
    }
  })

  test('default theme color swatch does not open picker', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    const swatches = page.locator('button[style*="background-color"]')
    await swatches.first().click()
    await expect(page.locator(PICKER)).not.toBeVisible()
  })

  test('editor shows CSS variables from style.css', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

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

  test('editor shows decoration variables', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    await expect(page.getByText('Decoration', { exact: true })).toBeVisible()
    await expect(page.getByText('Decoration Image')).toBeVisible()
    await expect(page.getByText('Decoration X')).toBeVisible()
    await expect(page.getByText('Decoration Y')).toBeVisible()
    await expect(page.getByText('Decoration Opacity')).toBeVisible()
  })

  test('range sliders are disabled for default theme', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    const sliders = page.locator('input[type="range"]')
    const count = await sliders.count()
    expect(count).toBeGreaterThan(0)
    for (let i = 0; i < count; i++) {
      await expect(sliders.nth(i)).toBeDisabled()
    }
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

  test('no scope selector dropdown', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()

    await expect(page.locator('[data-scope-selector]')).not.toBeVisible()
  })
})

test.describe('Theme Editor - Custom theme (editable)', () => {
  const THEME_NAME = 'test-editable'
  const port = process.env.TEST_PORT || '4445'

  test.beforeAll(async ({ request }) => {
    await request.post(`http://localhost:${port}/api/themes`, {
      data: { name: THEME_NAME, from: 'default' },
    })
  })

  test.afterAll(async ({ request }) => {
    await request.delete(`http://localhost:${port}/api/themes/${THEME_NAME}`)
  })

  test('custom theme has Save button', async ({ page }) => {
    await page.goto(`/_admin/themes/${THEME_NAME}`)
    await expect(page.getByText('Style')).toBeVisible()

    const saveBtn = page.getByRole('button', { name: 'Save' })
    await expect(saveBtn).toBeVisible()
    await expect(saveBtn).toBeDisabled()
  })

  test('custom theme has no read-only banner', async ({ page }) => {
    await page.goto(`/_admin/themes/${THEME_NAME}`)
    await expect(page.getByText('Style')).toBeVisible()
    await expect(page.getByText('Default theme is read-only')).not.toBeVisible()
  })

  test('color swatch opens picker on click', async ({ page }) => {
    await page.goto(`/_admin/themes/${THEME_NAME}`)
    await expect(page.getByText('Style')).toBeVisible()

    const swatches = page.locator('button[style*="background-color"]')
    await swatches.first().click()
    await expect(page.locator(PICKER)).toBeVisible()
  })

  test('color picker stays open while interacting', async ({ page }) => {
    await page.goto(`/_admin/themes/${THEME_NAME}`)
    await expect(page.getByText('Style')).toBeVisible()

    const swatches = page.locator('button[style*="background-color"]')
    await swatches.first().click()
    await expect(page.locator(PICKER)).toBeVisible()

    await page.locator(PICKER).click()
    await expect(page.locator(PICKER)).toBeVisible()
  })

  test('color picker closes on outside click', async ({ page }) => {
    await page.goto(`/_admin/themes/${THEME_NAME}`)
    await expect(page.getByText('Style')).toBeVisible()

    const swatches = page.locator('button[style*="background-color"]')
    await swatches.first().click()
    await expect(page.locator(PICKER)).toBeVisible()

    await page.getByText('Preview').click()
    await expect(page.locator(PICKER)).not.toBeVisible()
  })

  test('changing color in picker marks as unsaved', async ({ page }) => {
    await page.goto(`/_admin/themes/${THEME_NAME}`)
    await expect(page.getByText('Style')).toBeVisible()

    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    const swatches = page.locator('button[style*="background-color"]')
    await swatches.nth(2).click()
    await expect(page.locator(PICKER)).toBeVisible()

    const redInput = page.locator(PICKER).getByLabel('Red')
    await redInput.fill('128')
    await redInput.press('Tab')

    await expect(page.getByText('Unsaved changes')).toBeVisible()
  })

  test('typing hex in text input marks as unsaved', async ({ page }) => {
    await page.goto(`/_admin/themes/${THEME_NAME}`)
    await expect(page.getByText('Style')).toBeVisible()

    const accentInput = page.locator('input[type="text"]').filter({ hasText: '' }).nth(2)
    await accentInput.clear()
    await accentInput.fill('#ff0000')
    await accentInput.press('Enter')

    await expect(page.getByText('Unsaved changes')).toBeVisible()
  })

  test('range slider updates value and marks unsaved', async ({ page }) => {
    await page.goto(`/_admin/themes/${THEME_NAME}`)
    await expect(page.getByText('Style')).toBeVisible()

    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    const slider = page.locator('input[type="range"]').first()
    await slider.fill('75')

    await expect(page.getByText('Unsaved changes')).toBeVisible()
  })
})

test.describe('Theme Editor - Image Variables', () => {
  test('bg-image variable shows in default theme', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()
    await expect(page.getByText('Background Image')).toBeVisible()
  })

  test('deco-image variable shows in default theme', async ({ page }) => {
    await page.goto('/_admin/themes/default')
    await expect(page.getByText('Style')).toBeVisible()
    await expect(page.getByText('Decoration Image')).toBeVisible()
  })
})
