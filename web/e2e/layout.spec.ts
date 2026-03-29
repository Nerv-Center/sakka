import { test, expect } from '@playwright/test'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

test.describe('Layout', () => {
  test('loads layout page with default values', async ({ page }) => {
    await page.goto('/_kanri/layout')
    // "Layout" label in the toolbar
    await expect(page.locator('.ui-toolbar').getByText('Layout')).toBeVisible()

    // Default settings labels visible
    await expect(page.getByText('Content Max Width')).toBeVisible()
    await expect(page.getByText('Card Grid Density')).toBeVisible()

    // Sticky nav unchecked by default
    const stickyCheckbox = page.locator('.toggle-input')
    await expect(stickyCheckbox).not.toBeChecked()
  })

  test('save button disabled when no changes', async ({ page }) => {
    await page.goto('/_kanri/layout')
    await expect(page.getByText('Content Max Width')).toBeVisible()
    await expect(page.getByRole('button', { name: 'Save', exact: true })).toBeDisabled()
  })

  test('changing max width enables save', async ({ page }) => {
    await page.goto('/_kanri/layout')
    await expect(page.getByText('Content Max Width')).toBeVisible()

    await expect(page.getByRole('button', { name: 'Save', exact: true })).toBeDisabled()

    const slider = page.locator('input[type="range"]').first()
    await slider.fill('60')

    await expect(page.getByRole('button', { name: 'Save', exact: true })).toBeEnabled()
  })

  test('save layout changes and verify persistence', async ({ page }) => {
    await page.goto('/_kanri/layout')
    await expect(page.getByText('Content Max Width')).toBeVisible()

    const maxWidthSlider = page.locator('input[type="range"]').first()
    await maxWidthSlider.fill('60')

    const stickyCheckbox = page.locator('.toggle-input')
    await stickyCheckbox.check()

    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Saved', { exact: true })).toBeVisible({ timeout: 15_000 })

    // Reload and verify
    await page.reload()
    await expect(page.getByText('Content Max Width')).toBeVisible()
    await expect(page.locator('.toggle-input')).toBeChecked()

    // Restore
    await page.locator('input[type="range"]').first().fill('48')
    await page.locator('.toggle-input').uncheck()
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Saved', { exact: true })).toBeVisible({ timeout: 15_000 })
  })

  test('layout values persist via API', async ({ request }) => {
    const putRes = await request.put(`${API}/layout`, {
      data: { max_width: 72, sticky_nav: true, grid_min_width: 20 },
    })
    expect(putRes.ok()).toBeTruthy()

    const getRes = await request.get(`${API}/layout`)
    expect(getRes.ok()).toBeTruthy()
    const data = await getRes.json()
    expect(data.max_width).toBe(72)
    expect(data.sticky_nav).toBe(true)
    expect(data.grid_min_width).toBe(20)

    // Restore
    await request.put(`${API}/layout`, {
      data: { max_width: 48, sticky_nav: false, grid_min_width: 16 },
    })
  })
})
