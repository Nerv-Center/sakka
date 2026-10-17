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
  await page.getByRole('button', { name: 'Mobile · 375px', exact: true }).click()
  await expect.poll(() => frame.contentFrame().locator('html').evaluate(() => innerWidth)).toBe(375)
  expect(errors).toEqual([])
})

test('failed preview storage remains isolated when CSP blocks the blob fallback', async ({ page }) => {
  const messages: string[] = []
  page.on('console', message => messages.push(message.text()))
  await page.route('**/api/preview/html', route => route.fulfill({ status: 503, body: 'unavailable' }))
  await page.goto('/_kanri/admin/layout')
  const frame = page.locator('iframe.preview-frame:not(.preview-frame-hidden)')
  // The existing production CSP blocks blob navigation. This pins the denial,
  // not successful fallback rendering; recovery remains an availability limitation.
  await expect(frame).toHaveAttribute('src', /^blob:/)
  await expect.poll(() => messages.some(message => message.includes('blob:') && message.includes('frame-src'))).toBe(true)
  await expect(frame).toHaveAttribute('sandbox', 'allow-scripts')
  expect(await frame.evaluate((el: HTMLIFrameElement) => el.contentDocument)).toBeNull()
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
