import { expect, test } from './fixtures'

const url = '/_kanri/admin/baitai'
const now = Math.floor(Date.now() / 1000)
const sample = { id: 101, media_filename: 'example/a-long-video-filename-for-the-weekend-recording.mp4', space: 'example', backend: 'local', kind: 'video', status: 'processing', progress: 42, attempts: 1, last_error: null, created_at: now - 90, claimed_at: now - 60, completed_at: null, params: { crf: 23 }, outputs: [], output_path: null, source_specs: null, error_log: [] }

for (const theme of ['dark', 'light'] as const) {
  test(`empty encoding queue explains offline status at narrow widths in ${theme}`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' })
    await page.setViewportSize({ width: 540, height: 900 })
    await page.route('**/api/admin/baitai/jobs?*', route => route.fulfill({ json: { jobs: [], encoder_online: false } }))
    await page.goto(url)
    await expect(page.getByRole('heading', { name: 'No encoding jobs yet' })).toBeVisible()
    await expect(page.getByText('Encoder offline', { exact: true })).toBeVisible()
    await expect(page.getByRole('link', { name: 'Open media' })).toBeVisible()
    await expect(page.getByRole('table')).toHaveCount(0)
    await expect(page.getByRole('group', { name: 'Filter by status' })).toHaveCount(0)
    await expect(page.getByText(/live ·/)).toHaveCount(0)
    await page.screenshot({ path: testInfo.outputPath(`encoding-empty-${theme}.png`), fullPage: true })
    await page.setViewportSize({ width: 390, height: 844 })
    expect(await page.locator('#encoding-jobs-panel').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
    await page.getByRole('tab', { name: 'Jobs', exact: true }).focus()
    await page.keyboard.press('ArrowRight')
    await expect(page.getByRole('tab', { name: 'Presets', exact: true })).toBeFocused()
    await expect(page.getByText('Encoder offline', { exact: true })).toHaveCount(0)
    await expect(page.getByRole('heading', { name: 'No saved presets' })).toBeVisible()
  })
}

test('responsive jobs show real progress and keep selected details fresh', async ({ page }, testInfo) => {
  await page.emulateMedia({ colorScheme: 'dark', reducedMotion: 'reduce' })
  let complete = false
  await page.route('**/api/admin/baitai/jobs?*', route => route.fulfill({ json: { jobs: [{ ...sample, ...(complete ? { status: 'done', progress: 100 } : {}) }], encoder_online: true } }))
  await page.setViewportSize({ width: 1600, height: 1000 })
  await page.goto(url)
  await expect(page.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '42')
  await expect(page.getByText('42%', { exact: true })).toBeVisible()
  await expect(page.getByRole('group', { name: 'Detail panel position' })).toHaveCount(0)
  await page.screenshot({ path: testInfo.outputPath('encoding-jobs-desktop.png'), fullPage: true })
  await page.setViewportSize({ width: 540, height: 900 })
  await expect(page.locator('.data-card')).toHaveCount(1)
  const file = page.getByRole('button', { name: sample.media_filename, exact: true })
  await file.focus()
  await page.keyboard.press('Enter')
  const details = page.getByRole('region', { name: 'Job detail' })
  await expect(details).toBeVisible()
  await expect(details).toBeFocused()
  await expect(details.getByRole('button', { name: 'Cancel job' })).toBeVisible()
  await page.screenshot({ path: testInfo.outputPath('encoding-job-detail-narrow.png'), fullPage: true })
  expect(await page.locator('#encoding-jobs-panel').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
  complete = true
  await page.getByRole('button', { name: 'Refresh', exact: true }).click()
  await expect(details.getByText('Job completed successfully.')).toBeVisible()
  await expect(details.getByRole('button', { name: 'Cancel job' })).toHaveCount(0)
  await details.focus()
  await page.keyboard.press('Escape')
  await expect(file).toBeFocused()
  await file.press('Enter')
  await page.setViewportSize({ width: 390, height: 844 })
  expect(await page.locator('#encoding-jobs-panel').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
  await page.screenshot({ path: testInfo.outputPath('encoding-job-detail-mobile.png'), fullPage: true })
})

test('queue refresh failure retains rows and distinguishes unknown encoder status', async ({ page }) => {
  let fail = false
  await page.route('**/api/admin/baitai/jobs?*', route => fail ? route.fulfill({ status: 503, json: { error: 'Unavailable' } }) : route.fulfill({ json: { jobs: [sample], encoder_online: false } }))
  await page.goto(url)
  await expect(page.getByText('Encoder offline', { exact: true })).toBeVisible()
  fail = true
  await page.getByRole('button', { name: 'Refresh', exact: true }).click()
  await expect(page.getByText('Status unavailable', { exact: true })).toBeVisible()
  await expect(page.getByRole('button', { name: sample.media_filename, exact: true })).toBeVisible()
})
