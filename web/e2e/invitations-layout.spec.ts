import { test, expect } from './fixtures'

for (const scope of ['admin', 's/example']) {
  test(`${scope} invitations fit narrow screens and preserve the create flow`, async ({ page }, testInfo) => {
    for (const width of [540, 320]) {
      await page.setViewportSize({ width, height: 900 })
      await page.emulateMedia({ colorScheme: width === 540 ? 'dark' : 'light' })
      await page.goto(`/_kanri/${scope}/invitations`)
      await expect(page.getByRole('heading', { name: /^Invitations(?: — .+)?$/ })).toBeVisible()
      // The fixed-width panel used to open alongside and crush the list.
      await expect(page.getByRole('heading', { name: 'New invitation', exact: true })).not.toBeVisible()
      const surface = page.getByTestId('invitations-surface')
      const list = page.getByTestId('invitations-list')
      await expect(list.getByPlaceholder('Search…')).toBeInViewport({ ratio: 1 })
      expect(await surface.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
      await page.screenshot({ path: testInfo.outputPath(`invitation-list-${width}.png`) })
      await page.getByRole('button', { name: 'New invitation', exact: true }).click()
      const panel = page.getByTestId('invitation-panel')
      await expect(list).not.toBeVisible()
      await expect(panel).toBeInViewport({ ratio: 1 })
      await panel.getByRole('button', { name: 'More options' }).click()
      await panel.getByPlaceholder('Welcome!').fill(`Draft at ${width}`)
      await panel.getByRole('button', { name: 'Back to invitations' }).click()
      await expect(page.getByRole('button', { name: 'New invitation', exact: true })).toBeFocused()
      await page.getByRole('button', { name: 'New invitation', exact: true }).click()
      await expect(panel.getByPlaceholder('Welcome!')).toHaveValue(`Draft at ${width}`)
      // Resizing must reflow the current editor without clearing its draft.
      await page.setViewportSize({ width: 1440, height: 900 })
      await expect(list).toBeVisible()
      await page.screenshot({ path: testInfo.outputPath(`invitation-wide-${width}.png`) })
      await expect(panel.getByPlaceholder('Welcome!')).toHaveValue(`Draft at ${width}`)
      await page.setViewportSize({ width, height: 900 })
      await expect(panel.getByRole('button', { name: 'Create', exact: true })).toBeInViewport({ ratio: 1 })
      const created = page.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith('/invitations'))
      await panel.getByRole('button', { name: 'Create', exact: true }).click()
      expect((await created).ok()).toBe(true)
      await expect(panel.getByText('Invitation created', { exact: true })).toBeVisible()
      expect(await surface.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
      await page.screenshot({ path: testInfo.outputPath(`invitation-${width}.png`) })
      await panel.getByRole('button', { name: 'Back to invitations' }).click()
      await list.getByRole('button', { name: 'Details', exact: true }).first().click()
      await expect(panel.getByRole('heading', { name: 'Invitation details' })).toBeVisible()
      await expect(panel.getByRole('button', { name: 'Back to invitations' })).toBeInViewport({ ratio: 1 })
      expect(await surface.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
      await page.screenshot({ path: testInfo.outputPath(`invitation-details-${width}.png`) })
    }
  })
}

test('invitations use the available panel width and show creation errors in the editor', async ({ page }) => {
  // The measured surface has room for both columns at this viewport.
  await page.setViewportSize({ width: 1100, height: 800 })
  await page.goto('/_kanri/admin/invitations')
  const surface = page.getByTestId('invitations-surface')
  expect(await surface.evaluate(el => el.clientWidth)).toBeGreaterThanOrEqual(1024)
  await page.getByRole('button', { name: 'New invitation', exact: true }).click()
  await expect(page.getByTestId('invitations-list')).toBeVisible()
  await expect(page.getByTestId('invitation-panel')).toBeVisible()
  await page.route('**/api/admin/invitations', async route => {
    if (route.request().method() === 'POST') {
      await route.fulfill({ status: 503, contentType: 'application/json', body: JSON.stringify({ error: 'Try again later' }) })
    } else await route.continue()
  })
  await page.getByRole('button', { name: 'Create', exact: true }).click()
  await expect(page.getByTestId('invitation-panel').getByText('Try again later')).toBeVisible()
})
