import { test, expect } from './fixtures'

test('rail creation reaches the new space through search when compact shortcuts are full', async ({ page, request }, testInfo) => {
  for (let index = 0; index < 3; index++) {
    const existing = await request.post('/api/spaces', { data: { name: `Existing rail ${Date.now()} ${index}`, space_type: 'blog' } })
    expect(existing.ok(), await existing.text()).toBe(true)
  }
  // A short window keeps the rail with two space shortcuts; phones replace the rail with the menu.
  await page.setViewportSize({ width: 900, height: 560 })
  await page.goto('/_kanri/admin/baitai')
  await page.getByTestId('kanri-rail-new').click()
  await expect(page).toHaveURL(/admin\/spaces\?create=space$/)
  const name = page.getByRole('textbox', { name: 'Name', exact: true })
  await expect(name).toBeFocused()
  await page.getByRole('button', { name: 'Cancel', exact: true }).click()
  await expect(name).toHaveCount(0)
  await page.getByTestId('kanri-rail-new').click()
  await expect(name).toBeFocused()
  const newName = `Rail test ${Date.now()}`
  await name.fill(newName)
  const form = page.locator('form')
  await page.setViewportSize({ width: 540, height: 900 })
  // Waits for the rail-to-phone layout swap, and proves the typed draft survives it.
  await expect(name).toHaveValue(newName)
  expect(await form.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
  await page.screenshot({ path: testInfo.outputPath('space-create-narrow.png') })
  await page.setViewportSize({ width: 900, height: 560 })
  const created = page.waitForResponse(r => r.url().endsWith('/api/spaces') && r.request().method() === 'POST')
  await name.press('Enter')
  const response = await created
  expect(response.ok()).toBe(true)
  const space = await response.json()
  const rail = page.getByTestId(`kanri-rail-space-${space.slug}`)
  await expect(page).toHaveURL(/admin\/spaces$/)
  await expect(page.locator('[data-testid^=kanri-rail-space-]')).toHaveCount(2)
  await page.getByTestId('kanri-rail-spaces').click()
  const picker = page.getByTestId('kanri-space-picker')
  await picker.getByRole('combobox', { name: 'Search spaces…' }).fill(newName)
  await picker.getByRole('option').filter({ hasText: newName }).click()
  await expect(page).toHaveURL(new RegExp(`/s/${space.slug}/overview$`))
  await expect(rail).toBeVisible()
  await expect(rail).toHaveAttribute('aria-current', 'page')
  await expect(page.locator('[data-testid^=kanri-rail-space-]')).toHaveCount(2)
})

test('failed creation preserves the draft and permits retry', async ({ page }) => {
  await page.route('**/api/spaces', async route => {
    if (route.request().method() === 'POST') await route.fulfill({ status: 409, json: { error: 'Space already exists' } })
    else await route.continue()
  })
  await page.goto('/_kanri/admin/spaces?create=space')
  const name = page.getByRole('textbox', { name: 'Name', exact: true })
  await name.fill('Duplicate space')
  await page.getByRole('button', { name: 'Create', exact: true }).click()
  await expect(page.getByText('Space already exists', { exact: false })).toBeVisible()
  await expect(name).toHaveValue('Duplicate space')
  await expect(page.getByRole('button', { name: 'Create', exact: true })).toBeEnabled()
})
