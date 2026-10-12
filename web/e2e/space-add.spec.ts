import { test, expect } from './fixtures'

test('rail add opens creation, cancels, and adds a new space to the rail', async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 540, height: 900 })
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
  expect(await form.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
  await page.screenshot({ path: testInfo.outputPath('space-create-narrow.png') })
  const created = page.waitForResponse(r => r.url().endsWith('/api/spaces') && r.request().method() === 'POST')
  await name.press('Enter')
  const response = await created
  expect(response.ok()).toBe(true)
  const space = await response.json()
  const rail = page.getByTestId(`kanri-rail-space-${space.slug}`)
  await expect(rail).toBeVisible()
  await expect(page).toHaveURL(/admin\/spaces$/)
  await rail.click()
  await expect(page).toHaveURL(new RegExp(`/s/${space.slug}/overview$`))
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
