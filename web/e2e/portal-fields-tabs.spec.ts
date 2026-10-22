import { finishBuild, finishBuildId } from './_build'
import { test, expect } from './fixtures'

test('Branding owns navigation; a stale Portal saves only its sections', async ({ page, context }, testInfo) => {
  const errors: string[] = []
  page.on('pageerror', error => errors.push(error.message))
  await page.emulateMedia({ colorScheme: 'dark' })
  await page.setViewportSize({ width: 881, height: 1042 })
  expect((await page.request.patch('/api/settings/instance', { data: { 'site.nav_links': '[]' } })).ok()).toBe(true)
  await page.goto('/_kanri/admin/portal')
  await expect(page.getByTestId('portal-add-section')).toBeVisible()
  await expect(page.locator('.editor-tabs')).toHaveCount(0)
  await expect(page.locator('.branding-moved-link')).toHaveCount(0)
  const save = page.getByRole('button', { name: 'Save', exact: true })
  await page.locator('.preview-toggle').first().click()
  await expect(save).toBeDisabled()
  await page.locator('.preview-toggle').first().click()
  await page.getByTestId('portal-add-section').click()
  await page.getByTestId('portal-add-text').click()
  const count = await page.getByTestId('portal-section-row').count()

  const branding = await context.newPage()
  branding.on('pageerror', error => errors.push(error.message))
  await branding.emulateMedia({ colorScheme: 'dark' })
  await branding.setViewportSize({ width: 881, height: 1042 })
  await branding.goto('/_kanri/admin/settings/branding#nav-links')
  const links = branding.locator('[data-setting-id="nav-links"]')
  await links.getByRole('button', { name: 'Add link', exact: true }).click()
  await links.getByLabel('Label', { exact: true }).fill('About us')
  await links.getByLabel('Link destination', { exact: true }).fill('/about')
  for (const width of [881, 390, 320]) {
    await branding.setViewportSize({ width, height: 1042 })
    await links.scrollIntoViewIfNeeded()
    expect(await links.evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
    await expect(links.getByLabel('Label', { exact: true })).toHaveValue('About us')
    await branding.screenshot({ path: testInfo.outputPath(`branding-navigation-${width}.png`) })
  }
  // The server starts the rebuild and names it in the save response; the page
  // must not start a second one.
  let clientBuilds = 0
  branding.on('request', r => { if (r.url().endsWith('/api/build') && r.method() === 'POST') clientBuilds++ })
  const patched = branding.waitForResponse(r => r.url().endsWith('/api/settings/instance') && r.request().method() === 'PATCH')
  await links.getByRole('button', { name: 'Save links', exact: true }).click()
  const response = await patched
  expect(response.ok()).toBe(true)
  expect(response.request().postDataJSON()).toEqual({ 'site.nav_links': JSON.stringify([{ label: 'About us', url: '/about' }]) })
  await expect(links.getByRole('status')).toHaveText('Links saved')
  const { build_id: buildId } = await response.json() as { build_id?: string }
  expect(buildId, 'saving navigation links names the rebuild it started').toBeTruthy()
  expect((await finishBuildId(page.request, buildId!)).status).toBe('succeeded')
  expect(clientBuilds, 'the Branding page starts no build of its own').toBe(0)
  await branding.reload()
  await expect(links.getByLabel('Label', { exact: true })).toHaveValue('About us')

  const saved = page.waitForResponse(r => r.url().includes('/portal/config') && r.request().method() === 'PUT')
  const rebuilt = page.waitForResponse(r => r.url().endsWith('/api/build') && r.request().method() === 'POST', { timeout: 60000 })
  await save.click()
  const portalResponse = await saved
  expect(portalResponse.ok()).toBe(true)
  expect(Object.keys(portalResponse.request().postDataJSON())).toEqual(['sections'])
  expect((await finishBuild(page.request, await rebuilt)).status).toBe('succeeded')
  const portal = await (await page.request.get('/api/portal/config')).json()
  expect(portal.nav_links).toEqual([{ label: 'About us', url: '/about' }])
  expect(portal.sections).toHaveLength(count)
  await page.reload()
  await expect(page.getByTestId('portal-section-row')).toHaveCount(count)
  await page.screenshot({ path: testInfo.outputPath('portal-without-tabs.png') })
  expect(errors).toEqual([])
  await branding.close()
})

test('Portal fields have separated rows and stacked numeric labels on narrow screens', async ({ page }, testInfo) => {
  await page.emulateMedia({ colorScheme: 'dark' })
  await page.setViewportSize({ width: 881, height: 1042 })
  await page.goto('/_kanri/admin/portal')
  const section = page.getByTestId('portal-section-row').filter({ has: page.locator('.row-label', { hasText: 'Spaces' }) }).first()
  const count = section.locator('.field').filter({ has: page.getByText('Max spaces to show', { exact: true }) })
  await expect(count).toBeVisible()
  for (const width of [881, 540, 390, 320, 1440]) {
    await page.setViewportSize({ width, height: 1042 })
    await count.scrollIntoViewIfNeeded()
    const spacing = await count.evaluate(el => {
      const field = el.getBoundingClientRect()
      const previous = el.previousElementSibling!.getBoundingClientRect()
      const next = el.nextElementSibling!.getBoundingClientRect()
      const label = el.querySelector('.field-label')!.getBoundingClientRect()
      const control = el.querySelector('.num-stepper')!.getBoundingClientRect()
      return { above: field.top - previous.bottom, below: next.top - field.bottom,
        labelGap: control.top - label.bottom, aligned: Math.abs(label.left - control.left) }
    })
    expect(spacing.above).toBeGreaterThanOrEqual(12)
    expect(spacing.below).toBeGreaterThanOrEqual(12)
    expect(spacing.labelGap).toBeGreaterThanOrEqual(4)
    expect(spacing.aligned).toBeLessThanOrEqual(1)
    await page.screenshot({ path: testInfo.outputPath(`portal-fields-${width}.png`) })
  }
})
