import { test, expect } from '@playwright/test'

const PICKER = '[data-color-picker]'

test.describe('Theme Editor - Default (read-only)', () => {
  test('themes page lists default theme with built-in label', async ({ page }) => {
    await page.goto('/_kanri/themes')
    await expect(page.getByRole('heading', { name: 'Themes' })).toBeVisible()
    await expect(page.locator('.theme-name', { hasText: 'default' })).toBeVisible()
    await expect(page.getByText('Built-in')).toBeVisible()
  })

  test('clicking theme card navigates to editor', async ({ page }) => {
    await page.goto('/_kanri/themes')
    await page.getByRole('link', { name: 'default' }).click()
    await expect(page).toHaveURL(/\/_kanri\/themes\/default/)
  })

  test('default theme shows read-only banner', async ({ page }) => {
    await page.goto('/_kanri/themes/default')
    await expect(page.getByText('Default theme is read-only')).toBeVisible()
    await expect(page.getByText('Built-in')).toBeVisible()
  })

  test('default theme has no Save button', async ({ page }) => {
    await page.goto('/_kanri/themes/default')
    await expect(page.locator('.activity-bar')).toBeVisible()
    await expect(page.getByRole('button', { name: 'Save', exact: true })).not.toBeVisible()
  })

  test('default theme inputs are disabled', async ({ page }) => {
    await page.goto('/_kanri/themes/default')
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Text inputs in the active group should be disabled
    const inputs = page.locator('input[type="text"]')
    const count = await inputs.count()
    expect(count).toBeGreaterThan(0)
    for (let i = 0; i < count; i++) {
      await expect(inputs.nth(i)).toBeDisabled()
    }
  })

  test('default theme color swatch does not open picker', async ({ page }) => {
    await page.goto('/_kanri/themes/default')
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Colors group is active by default — swatches are inside the panel
    const swatch = page.locator('button[data-swatch="accent"]')
    await expect(swatch).toBeVisible({ timeout: 10_000 })
    await swatch.click()
    await expect(page.locator(PICKER)).not.toBeVisible()
  })

  test('editor shows group tabs', async ({ page }) => {
    await page.goto('/_kanri/themes/default')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await expect(page.getByRole('button', { name: 'Colors' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Type' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Background' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Header' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Footer' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Decoration' })).toBeVisible()
  })

  test('Colors group shows color variables by default', async ({ page }) => {
    await page.goto('/_kanri/themes/default')
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Colors group is active by default — wait for the panel to render
    // The Colors group vars are: fg, accent, muted, border, card-bg
    await expect(page.locator('label[title="Foreground"]')).toBeVisible()
    await expect(page.locator('label[title="Accent"]')).toBeVisible()
    await expect(page.locator('label[title="Muted Text"]')).toBeVisible()
    await expect(page.locator('label[title="Border"]')).toBeVisible()
    await expect(page.locator('label[title="Card Background"]')).toBeVisible()
  })

  test('clicking group tab switches controls', async ({ page }) => {
    await page.goto('/_kanri/themes/default')
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Switch to Type group
    await page.getByRole('button', { name: 'Type' }).click()
    await expect(page.getByText('Font Family')).toBeVisible()
    // Color vars should not be visible
    await expect(page.locator('label[title="Foreground"]')).not.toBeVisible()

    // Switch to Header group (formerly part of Sections)
    await page.getByRole('button', { name: 'Header' }).click()
    await expect(page.getByText('Header Background')).toBeVisible()

    // Switch to Background group
    await page.getByRole('button', { name: 'Background' }).click()
    await expect(page.getByText('Background Color')).toBeVisible()
  })

  test('Decoration group shows layer panel with empty state', async ({ page }) => {
    await page.goto('/_kanri/themes/default')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Decoration' }).click()
    await expect(page.getByText('No decoration layers')).toBeVisible()
    // Read-only theme: add buttons are hidden (v-if="!readOnly")
    await expect(page.getByText('Add images to overlay')).toBeVisible()
  })

  test('back button returns to themes list', async ({ page }) => {
    await page.goto('/_kanri/themes/default')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Themes' }).click()
    await expect(page).toHaveURL(/\/_kanri\/themes$/)
  })

  test('preview iframe loads a page', async ({ page }) => {
    await page.goto('/_kanri/themes/default')
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Double-buffered iframes: one visible, one hidden
    const iframe = page.locator('iframe.preview-frame:not(.preview-frame-hidden)')
    await expect(iframe).toBeVisible()

    const src = await iframe.getAttribute('src')
    expect(src).toBeTruthy()
  })

  test('no scope selector dropdown', async ({ page }) => {
    await page.goto('/_kanri/themes/default')
    await expect(page.locator('.activity-bar')).toBeVisible()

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
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    const saveBtn = page.getByRole('button', { name: 'Save', exact: true })
    await expect(saveBtn).toBeVisible()
    await expect(saveBtn).toBeDisabled()
  })

  test('custom theme has no read-only banner', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()
    await expect(page.getByText('Default theme is read-only')).not.toBeVisible()
  })

  test('color swatch opens picker on click', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Colors group is active by default; accent is in the Colors group
    const swatch = page.locator('button[data-swatch="accent"]')
    await expect(swatch).toBeVisible({ timeout: 10_000 })
    await swatch.click()
    await expect(page.locator(PICKER)).toBeVisible()
  })

  test('color picker stays open while interacting', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    const swatch = page.locator('button[data-swatch="accent"]')
    await expect(swatch).toBeVisible({ timeout: 10_000 })
    await swatch.click()
    await expect(page.locator(PICKER)).toBeVisible()

    await page.locator(PICKER).click()
    await expect(page.locator(PICKER)).toBeVisible()
  })

  test('color picker closes on outside click', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    const swatch = page.locator('button[data-swatch="accent"]')
    await expect(swatch).toBeVisible({ timeout: 10_000 })
    await swatch.click()
    await expect(page.locator(PICKER)).toBeVisible()

    // Click outside the picker on the toolbar (not on an iframe or picker)
    await page.locator('.ui-toolbar').click()
    await expect(page.locator(PICKER)).not.toBeVisible()
  })

  test('changing color in picker marks as unsaved', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    const accentSwatch = page.locator('button[data-swatch="accent"]')
    await expect(accentSwatch).toBeVisible({ timeout: 10_000 })
    await accentSwatch.click()
    await expect(page.locator(PICKER)).toBeVisible()

    const redInput = page.locator(PICKER).getByLabel('Red')
    await redInput.fill('128')
    await redInput.press('Tab')

    await expect(page.getByText('Unsaved changes')).toBeVisible()
  })

  test('typing hex in text input marks as unsaved', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    const accentInput = page.locator('input[data-var="accent"]')
    await expect(accentInput).toBeVisible({ timeout: 10_000 })
    await accentInput.clear()
    await accentInput.fill('#ff0000')
    await accentInput.press('Enter')

    await expect(page.getByText('Unsaved changes')).toBeVisible()
  })

  test('Background Image tab shows controls when image mode selected', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Background' }).click()
    // Click Image mode tab
    await page.locator('.bg-mode-btn').filter({ hasText: 'Image' }).click()

    // Empty state before any image is selected
    await expect(page.getByText('No image selected')).toBeVisible()
    await expect(page.getByText('Browse')).toBeVisible()
  })

  test('Background Image and Effect can both be active (coexistence)', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Background' }).click()

    // Switch to Effect tab and select an effect
    await page.locator('.bg-mode-btn').filter({ hasText: 'Effect' }).click()
    await page.locator('.bg-select').selectOption('starfield')

    // Switch to Image tab — effect should still be marked as active
    await page.locator('.bg-mode-btn').filter({ hasText: 'Image' }).click()
    // The effect mode button should still have the green "live" dot
    const effectBtn = page.locator('.bg-mode-btn').filter({ hasText: 'Effect' })
    await expect(effectBtn.locator('.bg-mode-live')).toBeVisible()
  })

  test('Sky effect shows all option controls', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Background' }).click()
    await page.locator('.bg-mode-btn').filter({ hasText: 'Effect' }).click()
    await page.locator('.bg-select').selectOption('sky')

    // Time of Day segmented buttons
    await expect(page.getByRole('button', { name: 'auto' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'day' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'sunset' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'night' })).toBeVisible()

    // Range sliders
    await expect(page.getByText('Clouds')).toBeVisible()
    await expect(page.getByText('Wind Speed')).toBeVisible()
    await expect(page.getByText('Ships')).toBeVisible()

    // Checkboxes
    await expect(page.getByLabel('Zeppelins')).toBeVisible()
    await expect(page.getByLabel('Galleons')).toBeVisible()
    await expect(page.getByLabel('Castle')).toBeVisible()
    await expect(page.getByLabel('Mouse parallax')).toBeVisible()
  })

  test('Sky effect time-of-day buttons toggle correctly', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Background' }).click()
    await page.locator('.bg-mode-btn').filter({ hasText: 'Effect' }).click()
    await page.locator('.bg-select').selectOption('sky')

    // Default is 'day'
    const dayBtn = page.locator('.bg-seg-btn').filter({ hasText: 'day' })
    await expect(dayBtn).toHaveClass(/bg-seg-active/)

    // Click night
    await page.locator('.bg-seg-btn').filter({ hasText: 'night' }).click()
    await expect(page.locator('.bg-seg-btn').filter({ hasText: 'night' })).toHaveClass(/bg-seg-active/)
    await expect(dayBtn).not.toHaveClass(/bg-seg-active/)

    // Click auto
    await page.locator('.bg-seg-btn').filter({ hasText: 'auto' }).click()
    await expect(page.locator('.bg-seg-btn').filter({ hasText: 'auto' })).toHaveClass(/bg-seg-active/)
  })

  test('Sky effect checkboxes toggle independently', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Background' }).click()
    await page.locator('.bg-mode-btn').filter({ hasText: 'Effect' }).click()
    await page.locator('.bg-select').selectOption('sky')

    // All checked by default
    await expect(page.getByLabel('Zeppelins')).toBeChecked()
    await expect(page.getByLabel('Galleons')).toBeChecked()
    await expect(page.getByLabel('Castle')).toBeChecked()
    await expect(page.getByLabel('Mouse parallax')).toBeChecked()

    // Uncheck zeppelins
    await page.getByLabel('Zeppelins').uncheck()
    await expect(page.getByLabel('Zeppelins')).not.toBeChecked()
    // Galleons should still be checked
    await expect(page.getByLabel('Galleons')).toBeChecked()
  })

  test('Decoration panel shows empty state and add button', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Decoration' }).click()
    await expect(page.getByText('No decoration layers')).toBeVisible()
    await expect(page.getByRole('button', { name: '+ Image layer' })).toBeVisible()
  })

  test('Body panel shows preset/custom toggle on auth scope', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Switch to login scope
    // Open the SearchSelect scope picker and choose Login / Register
    await page.getByRole('button', { name: /All pages/ }).click()
    await page.locator('.z-50.rounded-lg').getByText('Login / Register').click()

    // Switch to Body group
    await page.getByRole('button', { name: 'Body' }).click()

    // Preset/Custom toggle should be visible
    await expect(page.getByText('Presets')).toBeVisible()
    await expect(page.getByText('Custom')).toBeVisible()
  })

  test('preset grid shows on auth scope Body panel', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Open the SearchSelect scope picker and choose Login / Register
    await page.getByRole('button', { name: /All pages/ }).click()
    await page.locator('.z-50.rounded-lg').getByText('Login / Register').click()
    await page.getByRole('button', { name: 'Body' }).click()

    // Preset cards should be visible
    await expect(page.getByText('Night Sky')).toBeVisible()
    await expect(page.getByText('Mondrian')).toBeVisible()
    await expect(page.getByText('Pappi')).toBeVisible()
    await expect(page.getByText('Clean')).toBeVisible()
  })

  test('clicking a preset marks it as unsaved', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Open the SearchSelect scope picker and choose Login / Register
    await page.getByRole('button', { name: /All pages/ }).click()
    await page.locator('.z-50.rounded-lg').getByText('Login / Register').click()
    await page.getByRole('button', { name: 'Body' }).click()

    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    // Click a preset
    await page.locator('.bp-preset').filter({ hasText: 'Mondrian' }).click()

    await expect(page.getByText('Unsaved changes')).toBeVisible()
  })

  test('custom mode shows effect dropdown and card grid', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Open the SearchSelect scope picker and choose Login / Register
    await page.getByRole('button', { name: /All pages/ }).click()
    await page.locator('.z-50.rounded-lg').getByText('Login / Register').click()
    await page.getByRole('button', { name: 'Body' }).click()

    // Switch to Custom mode
    await page.locator('.bp-mode-btn').filter({ hasText: 'Custom' }).click()

    // Effect dropdown and card grid should be visible
    await expect(page.locator('.bp-select')).toBeVisible()
    await expect(page.locator('.bp-card-grid')).toBeVisible()
  })

  test('selecting effect in custom mode shows paired badge on matching card', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Open the SearchSelect scope picker and choose Login / Register
    await page.getByRole('button', { name: /All pages/ }).click()
    await page.locator('.z-50.rounded-lg').getByText('Login / Register').click()
    await page.getByRole('button', { name: 'Body' }).click()

    // Switch to Custom
    await page.locator('.bp-mode-btn').filter({ hasText: 'Custom' }).click()

    // Select prism effect
    await page.locator('.bp-select').selectOption('prism')

    // The paired card should show a "Paired" badge
    await expect(page.locator('.bp-suggest-badge')).toBeVisible()
  })

  test('double-buffer preview has two iframes', async ({ page }) => {
    await page.goto(`/_kanri/themes/${THEME_NAME}`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    const iframes = page.locator('iframe.preview-frame')
    await expect(iframes).toHaveCount(2)

    // One should be visible, one hidden
    const visible = page.locator('iframe.preview-frame:not(.preview-frame-hidden)')
    const hidden = page.locator('iframe.preview-frame.preview-frame-hidden')
    await expect(visible).toHaveCount(1)
    await expect(hidden).toHaveCount(1)
  })
})

test.describe('Theme Editor - Image Variables', () => {
  test('Background group shows mode tabs', async ({ page }) => {
    await page.goto('/_kanri/themes/default')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Background' }).click()
    // Default mode is Solid — verify mode tabs are visible
    await expect(page.locator('.bg-mode-btn').filter({ hasText: 'Solid' })).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.bg-mode-btn').filter({ hasText: 'Image' })).toBeVisible()
    await expect(page.locator('.bg-mode-btn').filter({ hasText: 'Effect' })).toBeVisible()
    // Solid mode shows Background Color
    await expect(page.getByText('Background Color')).toBeVisible()
  })

  test('Decoration group shows empty state text', async ({ page }) => {
    await page.goto('/_kanri/themes/default')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Decoration' }).click()
    // Read-only theme: no add buttons, but description text is visible
    await expect(page.getByText('No decoration layers')).toBeVisible({ timeout: 10_000 })
  })
})

test.describe('Theme CRUD', () => {
  const THEME = 'e2e-crud-theme'
  const port = process.env.TEST_PORT || '4445'

  test.afterAll(async ({ request }) => {
    // Ensure cleanup even if create test passes but delete test fails
    await request.delete(`http://localhost:${port}/api/themes/${THEME}`)
  })

  test('create a new theme via UI', async ({ page }) => {
    await page.goto('/_kanri/themes')
    await expect(page.getByRole('heading', { name: 'Themes' })).toBeVisible()

    // Open the new theme form
    await page.getByRole('button', { name: 'New Theme' }).click()

    // Create button should be disabled with empty name
    const createBtn = page.getByRole('button', { name: 'Create' })
    await expect(createBtn).toBeDisabled()

    // Fill the name
    await page.getByPlaceholder('e.g. cyberpunk-home').fill(THEME)
    await expect(createBtn).toBeEnabled()
    await createBtn.click()

    // Theme should appear in the list
    await expect(page.getByText(THEME)).toBeVisible({ timeout: 5000 })
  })

  test('delete a theme via UI', async ({ page }) => {
    // Ensure theme exists
    await fetch(`http://localhost:${port}/api/themes`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ name: THEME, from: 'default' }),
    })

    await page.goto('/_kanri/themes')
    await expect(page.getByText(THEME)).toBeVisible({ timeout: 5000 })

    // Handle the confirm dialog
    page.on('dialog', dialog => dialog.accept())

    // Click delete on the theme row (use title to find the right button)
    await page.getByTitle('Delete').click()

    // Theme should disappear
    await expect(page.getByText(THEME)).not.toBeVisible({ timeout: 5000 })
  })

  test('default theme has no delete button', async ({ page }) => {
    await page.goto('/_kanri/themes')
    await expect(page.getByText('Built-in')).toBeVisible({ timeout: 5000 })

    // Default theme uses v-if — no Delete button rendered for it.
    // Scope to the theme card containing the "Built-in" badge.
    const defaultCard = page.locator('.theme-card').filter({ hasText: 'Built-in' })
    // The footer actions should only have a Duplicate button, no Delete
    await expect(defaultCard.getByTitle('Delete')).not.toBeVisible()
  })
})
