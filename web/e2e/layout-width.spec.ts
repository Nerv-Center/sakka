import { test, expect } from './fixtures'

test('layout controls leave the full editor width available to the preview', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1000 })
  await page.goto('/_kanri/admin/layout')
  const controls = page.getByTestId('editor-controls')
  const preview = page.getByTestId('editor-preview')
  await expect(controls).toBeVisible()
  await expect(preview).toBeVisible()
  const c = (await controls.boundingBox())!
  const p = (await preview.boundingBox())!
  expect(p.y).toBeGreaterThanOrEqual(c.y + c.height - 1)
  expect(Math.abs(p.width - c.width)).toBeLessThan(2)
  // Layout keeps the side navigation; the preview takes the whole width beside it.
  const surface = (await page.locator('.kanri-surface').boundingBox())!
  expect(p.width).toBeGreaterThan(surface.width - 2)
})

test('width ceilings are explained without implying mobile overflow', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1000 })
  await page.goto('/_kanri/admin/layout')
  await expect(page.getByRole('group', { name: 'Layout section' })).toBeVisible()
  await expect(page.locator('.fit-meter')).toHaveCount(0)
  await expect(page.locator('.rs-refs')).toHaveCount(0)
  await page.getByRole('button', { name: 'Cards', exact: true }).click()
  await page.getByTestId('card-details').click()
  await expect(page.getByText('Minimum card width', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Mobile (375px)', exact: true }).click()
  const frame = page.locator('iframe.preview-frame:not(.preview-frame-hidden)')
  await expect.poll(() => frame.contentFrame().locator('html').evaluate(() => innerWidth)).toBe(375)
  await expect.poll(() => frame.contentFrame().locator('.content-wrap').evaluate(el => el.getBoundingClientRect().width)).toBeLessThanOrEqual(375)
  // Changing the simulation must not change or dirty site settings.
  await expect(page.getByRole('button', { name: 'Publish', exact: true })).toBeDisabled()
  await page.getByRole('button', { name: 'Desktop (1280px)', exact: true }).click()
  await expect.poll(() => frame.contentFrame().locator('html').evaluate(() => innerWidth)).toBe(1280)
  await page.setViewportSize({ width: 540, height: 840 })
  await page.getByRole('group', { name: 'Editor view', exact: true }).getByRole('button', { name: 'Preview', exact: true }).click()
  await expect.poll(() => frame.contentFrame().locator('html').evaluate(() => innerWidth)).toBe(1280)
  await expect(page.getByRole('button', { name: 'Actual size', exact: true })).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByTestId('preview-scale')).toHaveCount(0)
  await page.getByRole('button', { name: 'Fit overview', exact: true }).click()
  await expect(page.getByTestId('preview-scale')).toContainText('Scaled to')
  expect(await page.locator('.kanri-surface').evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
  const custom = page.getByRole('spinbutton', { name: 'Preview width', exact: true })
  await custom.fill('430')
  await custom.press('Tab')
  await expect.poll(() => frame.contentFrame().locator('html').evaluate(() => innerWidth)).toBe(430)
  // Changing fixture pages retains the simulated viewport across iframe swaps.
  await page.getByRole('button', { name: 'Wiki page', exact: true }).click()
  await expect.poll(() => frame.contentFrame().locator('html').evaluate(() => innerWidth)).toBe(430)
  // Fit takes the whole width of the area that holds the preview, in whole pixels.
  const host = frame.locator('xpath=ancestor::*[contains(concat(" ", normalize-space(@class), " "), " viewport-host ")][1]')
  const available = await host.evaluate(el => Math.floor(el.getBoundingClientRect().width))
  expect(available, 'the preview area must differ from the 430 px custom width').not.toBe(430)
  await page.getByRole('button', { name: 'Fit available space', exact: true }).click()
  await expect.poll(() => frame.contentFrame().locator('html').evaluate(() => innerWidth)).toBe(available)
  await expect(page.getByRole('button', { name: 'Publish', exact: true })).toBeDisabled()
})
