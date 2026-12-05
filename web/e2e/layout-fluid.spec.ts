import { finishBuild, rebuild } from './_build'
import { test, expect } from './fixtures'

// A worker's database persists between tests; keep this suite's saved layout
// changes from affecting other layout regression tests.
test.afterEach(async ({ request }) => {
  await request.put('/api/layout', { data: { reset: [
    'max_width', 'post_width', 'post_follows_page', 'grid_min_width', 'grid_max_columns',
  ] } })
  await rebuild(request)
})

test('column cap fits the real grid, saves, and returns to Automatic', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1100 })
  await page.goto('/_kanri/admin/layout')
  const width = page.getByRole('spinbutton', { name: 'Page width', exact: true })
  await width.fill('100'); await width.press('Tab')
  await page.getByRole('button', { name: 'Cards', exact: true }).click()
  await page.getByRole('radio', { name: '3', exact: true }).check()
  await page.getByTestId('card-details').click()
  const min = page.getByRole('spinbutton', { name: 'Minimum card width', exact: true })
  await min.fill('10'); await min.press('Tab')
  await page.getByRole('button', { name: 'Desktop (1280px)', exact: true }).click()
  const frame = page.locator('iframe.preview-frame:not(.preview-frame-hidden)')
  const grid = () => frame.contentFrame().locator('.space-grid')
  const columns = () => grid().evaluate(el => getComputedStyle(el).gridTemplateColumns.split(' ').length)
  await expect.poll(columns).toBe(3)
  await expect(page.getByText('3 columns in preview', { exact: false })).toBeVisible()
  // Gap changes use the same CSS variable as the column formula.
  await grid().evaluate(el => (el as HTMLElement).style.setProperty('--grid-gap', '2rem'))
  await expect.poll(columns).toBe(3)
  await page.getByRole('radio', { name: '1', exact: true }).check()
  await expect.poll(columns).toBe(1)
  await page.getByRole('radio', { name: '3', exact: true }).check()
  // Publish feedback follows the site build, not just the settings write.
  const built = page.waitForResponse(r => r.url().endsWith('/api/build') && r.request().method() === 'POST')
  await page.getByRole('button', { name: 'Publish', exact: true }).click()
  expect((await finishBuild(page.request, await built)).status).toBe('succeeded')
  await expect(page.getByTestId('publish-state')).toHaveText('Published', { timeout: 30_000 })
  await page.reload()
  await page.getByRole('button', { name: 'Cards', exact: true }).click()
  await expect(page.getByRole('radio', { name: '3', exact: true })).toBeChecked()
  await page.getByRole('button', { name: 'Desktop (1280px)', exact: true }).click()
  await expect.poll(columns).toBe(3)
  // Verify the published stylesheet, independently of the editor's injected
  // preview rules. A later edit must then recreate the live preview layer.
  await frame.contentFrame().locator('html').evaluate(() => {
    document.getElementById('sakka-layout-toggles')?.remove()
    document.documentElement.removeAttribute('style')
  })
  await expect.poll(columns).toBe(3)
  await page.getByRole('radio', { name: 'Automatic', exact: true }).check()
  await expect.poll(columns).toBeGreaterThan(3)
  // The cap must leave specialized minimal/list-style cards alone.
  await page.getByRole('radio', { name: '3', exact: true }).check()
  await grid().evaluate(el => el.classList.add('space-grid--minimal'))
  await expect.poll(columns).toBe(1)
})

test('large minimums yield one fitting column on a phone', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1000 })
  await page.goto('/_kanri/admin/layout')
  await page.getByRole('button', { name: 'Cards', exact: true }).click()
  await page.getByRole('radio', { name: '6', exact: true }).check()
  await page.getByTestId('card-details').click()
  const min = page.getByRole('spinbutton', { name: 'Minimum card width', exact: true })
  await min.fill('28'); await min.press('Tab')
  await page.getByRole('button', { name: 'Mobile (375px)', exact: true }).click()
  const frame = page.locator('iframe.preview-frame:not(.preview-frame-hidden)')
  await expect.poll(() => frame.contentFrame().locator('html').evaluate(() => {
    const doc = document
    const grid = doc.querySelector('.space-grid')!
    return { columns: window.getComputedStyle(grid).gridTemplateColumns.split(' ').length, overflow: doc.documentElement.scrollWidth > doc.documentElement.clientWidth }
  })).toEqual({ columns: 1, overflow: false })
})

test('body linking survives reload and regions never change geometry', async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 1440, height: 1100 })
  await page.goto('/_kanri/admin/layout')
  const body = page.getByRole('spinbutton', { name: 'Content width', exact: true })
  await body.fill('30'); await body.press('Tab')
  const pageWidth = page.getByRole('spinbutton', { name: 'Page width', exact: true })
  await pageWidth.fill('60'); await pageWidth.press('Tab')
  await page.getByRole('checkbox', { name: 'Content follows page' }).check()
  await expect(body).toBeHidden()
  await page.getByRole('button', { name: 'Desktop (1280px)', exact: true }).click()
  const frame = page.locator('iframe.preview-frame:not(.preview-frame-hidden)')
  const measure = () => frame.contentFrame().locator('html').evaluate(() => {
    const doc = document, win = window
    const content = doc.querySelector('.content-wrap')!, body = doc.querySelector('.post-body')!
    const rect = body.getBoundingClientRect()
    return { width: rect.width, height: rect.height, screenColor: win.getComputedStyle(doc.body).backgroundColor, pageColor: win.getComputedStyle(content).backgroundColor, bodyColor: win.getComputedStyle(body).backgroundColor }
  })
  await expect.poll(async () => (await measure()).width).toBe(928)
  const before = await measure()
  expect(before.screenColor).not.toBe(before.pageColor)
  expect(before.bodyColor).not.toBe(before.pageColor)
  await page.getByRole('checkbox', { name: 'Show regions' }).uncheck()
  const after = await measure()
  expect(after.width).toBe(before.width)
  expect(after.height).toBe(before.height)
  // Publish feedback follows the site build, not just the settings write.
  const built = page.waitForResponse(r => r.url().endsWith('/api/build') && r.request().method() === 'POST')
  await page.getByRole('button', { name: 'Publish', exact: true }).click()
  expect((await finishBuild(page.request, await built)).status).toBe('succeeded')
  await expect(page.getByTestId('publish-state')).toHaveText('Published', { timeout: 30_000 })
  await page.reload()
  await expect(page.getByRole('checkbox', { name: 'Content follows page' })).toBeChecked()
  await page.getByRole('checkbox', { name: 'Content follows page' }).uncheck()
  await expect(body).toHaveValue('30')
  await expect(frame.contentFrame().locator('.post-body')).toBeVisible()
  await page.screenshot({ path: testInfo.outputPath('page-desktop.png') })
  await page.getByRole('button', { name: 'Cards', exact: true }).click()
  await expect(frame.contentFrame().getByRole('heading', { name: 'Space cards', exact: true })).toBeVisible()
  await page.screenshot({ path: testInfo.outputPath('cards-desktop.png') })
  await page.setViewportSize({ width: 390, height: 844 })
  await page.getByRole('group', { name: 'Editor view', exact: true }).getByRole('button', { name: 'Controls', exact: true }).click()
  expect(await page.getByTestId('editor-controls').evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
  await page.screenshot({ path: testInfo.outputPath('cards-phone.png') })
})
