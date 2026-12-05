import { test, expect } from './fixtures'

test('layout controls and measurements work while the preview stays opaque', async ({ page }) => {
  const errors: string[] = []
  page.on('pageerror', error => errors.push(error.message))
  await page.setViewportSize({ width: 1440, height: 1000 })
  await page.goto('/_kanri/admin/layout')
  const frame = page.locator('iframe.preview-frame:not(.preview-frame-hidden)')
  await expect(frame.contentFrame().locator('.post-body')).toBeVisible()
  const width = page.getByRole('spinbutton', { name: 'Page width', exact: true })
  await width.fill('32'); await width.press('Tab')
  await expect.poll(() => frame.contentFrame().locator('html').evaluate(el => (el as HTMLElement).style.getPropertyValue('--max-width'))).toBe('32rem')
  await expect(frame).toHaveAttribute('sandbox', 'allow-scripts')
  expect(await frame.evaluate((el: HTMLIFrameElement) => el.contentDocument)).toBeNull()
  expect(await frame.contentFrame().locator('html').evaluate(() => {
    try { void parent.document; return false } catch { return true }
  })).toBe(true)
  expect(await frame.contentFrame().locator('html').evaluate(() => {
    try { void localStorage.length; return false } catch { return true }
  })).toBe(true)
  expect(await frame.contentFrame().locator('html').evaluate(async () => {
    try { await (await fetch('/api/auth/me', { credentials: 'include' })).text(); return false } catch { return true }
  })).toBe(true)
  await page.getByRole('button', { name: 'Cards', exact: true }).click()
  await page.getByRole('radio', { name: '2', exact: true }).check()
  await expect(frame.contentFrame().locator('.space-grid')).toBeVisible()
  await expect(page.getByText(/columns? in preview/)).toBeVisible()
  await page.getByRole('checkbox', { name: 'Show regions' }).uncheck()
  await expect(frame.contentFrame().locator('[data-sakka-hl]')).toHaveCount(0)
  await page.setViewportSize({ width: 390, height: 844 })
  await page.getByRole('group', { name: 'Editor view', exact: true }).getByRole('button', { name: 'Preview', exact: true }).click()
  await page.getByRole('button', { name: 'Mobile (375px)', exact: true }).click()
  await expect.poll(() => frame.contentFrame().locator('html').evaluate(() => innerWidth)).toBe(375)
  expect(errors).toEqual([])
})

for (const mode of ['light', 'dark'] as const) for (const width of [1440, 390]) {
  test(`initial preview failure recovers with Retry at ${width}px in ${mode}`, async ({ page }) => {
    const errors: string[] = []
    page.on('pageerror', error => errors.push(error.message))
    await page.emulateMedia({ colorScheme: mode })
    await page.setViewportSize({ width, height: 900 })
    await page.route('**/api/preview/html', route => route.fulfill({ status: 503, body: 'unavailable' }))
    await page.goto('/_kanri/admin/layout')
    if (width === 390) await page.getByRole('group', { name: 'Editor view', exact: true }).getByRole('button', { name: 'Preview', exact: true }).click()
    await expect(page.getByRole('alert')).toContainText('Preview unavailable')
    await expect(page.locator('iframe[src^="blob:"]')).toHaveCount(0)
    await page.getByRole('alert').scrollIntoViewIfNeeded()
    await page.screenshot({ path: test.info().outputPath(`initial-error-${width}-${mode}.png`) })
    await page.unroute('**/api/preview/html')
    await page.getByRole('button', { name: 'Retry', exact: true }).click()
    const frame = page.locator('iframe.preview-frame:not(.preview-frame-hidden)')
    await expect(frame.contentFrame().locator('.post-body')).toBeVisible()
    await expect(page.getByRole('alert')).toHaveCount(0)
    await expect(frame).toHaveAttribute('sandbox', 'allow-scripts')
    expect(await frame.evaluate((el: HTMLIFrameElement) => el.contentDocument)).toBeNull()
    expect(errors).toEqual([])
  })
}

test('failed update keeps the last preview and Retry renders the latest draft', async ({ page }) => {
  await page.goto('/_kanri/admin/layout')
  const frame = page.locator('iframe.preview-frame:not(.preview-frame-hidden)')
  await expect(frame.contentFrame().locator('.post-body')).toBeVisible()
  const oldUrl = await frame.getAttribute('src')
  await page.route('**/api/preview/html', route => route.fulfill({ status: 503, body: 'unavailable' }))
  await page.getByRole('button', { name: 'Wiki page', exact: true }).click()
  await expect(page.getByRole('alert')).toContainText('Showing the previous preview.')
  await expect(frame).toHaveAttribute('src', oldUrl!)
  await expect(frame.contentFrame().locator('.post-body')).toBeVisible()
  await page.screenshot({ path: test.info().outputPath('retained-preview.png') })
  await page.unroute('**/api/preview/html')
  await page.getByRole('button', { name: 'Retry', exact: true }).click()
  await expect(frame.contentFrame().locator('.wiki-content')).toBeVisible()
  await expect(page.getByRole('alert')).toHaveCount(0)
})

test('a missing preview token cannot replace the last good document', async ({ page }) => {
  test.setTimeout(45000)
  await page.goto('/_kanri/admin/layout')
  const frame = page.locator('iframe.preview-frame:not(.preview-frame-hidden)')
  await expect(frame.contentFrame().locator('.post-body')).toBeVisible()
  const oldUrl = await frame.getAttribute('src')
  await page.route('**/api/preview/html/*', route => route.fulfill({ status: 404, body: 'Not found' }))
  await page.getByRole('button', { name: 'Wiki page', exact: true }).click()
  await expect(page.getByRole('alert')).toContainText('Showing the previous preview.', { timeout: 20000 })
  await expect(frame).toHaveAttribute('src', oldUrl!)
  await page.unroute('**/api/preview/html/*')
  await page.getByRole('button', { name: 'Retry', exact: true }).click()
  await expect(frame.contentFrame().locator('.wiki-content')).toBeVisible()
})

test('portal preparation failure offers Retry without an unhandled error', async ({ page }) => {
  const errors: string[] = []
  page.on('pageerror', error => errors.push(error.message))
  await page.setViewportSize({ width: 1440, height: 1000 })
  await page.route('**/api/admin/home/portal/preview', route => route.fulfill({ status: 503, contentType: 'application/json', body: '{"error":"Preview unavailable"}' }))
  await page.goto('/_kanri/admin/portal')
  const preview = page.locator('.preview-pane')
  await expect(preview.getByRole('alert')).toContainText('Preview unavailable')
  await page.unroute('**/api/admin/home/portal/preview')
  await preview.getByRole('button', { name: 'Retry', exact: true }).click()
  await expect(preview.locator('iframe')).toBeVisible()
  await expect(page.getByRole('alert')).toHaveCount(0)
  expect(errors).toEqual([])
})

test('theme mode and visibility controls reach the isolated preview', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1000 })
  await page.goto('/_kanri/admin/themes/vanilla-base/edit')
  const frame = page.locator('iframe.preview-frame:not(.preview-frame-hidden)')
  const root = frame.contentFrame().locator('html')
  await expect(root).toHaveAttribute('data-theme', 'light')
  await page.getByRole('button', { name: 'Dark', exact: true }).click()
  await expect(root).toHaveAttribute('data-theme', 'dark')
  await page.getByRole('button', { name: 'Light', exact: true }).click()
  await expect(root).toHaveAttribute('data-theme', 'light')
  await page.getByTitle('Toggle header', { exact: true }).click()
  await expect(frame.contentFrame().locator('.site-header')).toBeHidden()
  await page.getByTitle('Toggle header', { exact: true }).click()
  await expect(frame.contentFrame().locator('.site-header')).toBeVisible()
  expect(await frame.evaluate((el: HTMLIFrameElement) => el.contentDocument)).toBeNull()
})
