import { finishBuildId } from './_build'
import { test, expect } from './fixtures'
import { addPortalSection, homePortalState, publishHomeDraft, publishPortal } from './_portal'

test('Branding owns navigation; publishing a stale home Portal keeps the links', async ({ page, context, request }, testInfo) => {
  const errors: string[] = []
  page.on('pageerror', error => errors.push(error.message))
  await page.emulateMedia({ colorScheme: 'dark' })
  await page.setViewportSize({ width: 881, height: 1042 })
  expect((await page.request.patch('/api/settings/instance', { data: { 'site.nav_links': '[]' } })).ok()).toBe(true)
  const original = (await homePortalState(request)).draft
  try {
    await page.goto('/_kanri/admin/portal')
    await expect(page.getByTestId('save-draft')).toBeEnabled()
    await addPortalSection(page, 'Text')
    const rows = page.locator('.desktop-outline .section-name')
    const count = await rows.count()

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
    await branding.close()

    // The Portal opened before the links changed saves only its document.
    const saved = page.waitForResponse(r => r.url().endsWith('/api/admin/home/portal/editor') && r.request().method() === 'PUT')
    await page.getByTestId('save-draft').click()
    const portalResponse = await saved
    expect(portalResponse.ok(), await portalResponse.text()).toBe(true)
    const body = portalResponse.request().postDataJSON() as { draft: Record<string, unknown> }
    expect(Object.keys(body)).toEqual(['draft', 'expected_revision'])
    expect(Object.keys(body.draft)).toEqual(['document'])
    await publishPortal(page)
    const { values } = await (await request.get('/api/settings/instance')).json() as { values: Record<string, unknown> }
    expect(JSON.parse(String(values['site.nav_links']))).toEqual([{ label: 'About us', url: '/about' }])
    expect((await homePortalState(request)).draft.document.sections).toHaveLength(original.document.sections.length + 1)
    await page.goto(`/?_cb=${Date.now()}`)
    await expect(page.locator('.sakka-site-header-links').getByRole('link', { name: 'About us', exact: true })).toBeAttached()

    await page.goto('/_kanri/admin/portal')
    await expect(page.getByTestId('save-draft')).toBeEnabled()
    await expect(rows).toHaveCount(count)
    await page.screenshot({ path: testInfo.outputPath('portal-without-tabs.png') })
    expect(errors).toEqual([])
  } finally {
    await publishHomeDraft(request, original)
  }
})

test('home Portal fields have separated rows and stacked labels on narrow screens', async ({ page }, testInfo) => {
  await page.emulateMedia({ colorScheme: 'dark' })
  await page.setViewportSize({ width: 881, height: 1042 })
  await page.goto('/_kanri/admin/portal')
  await expect(page.getByTestId('save-draft')).toBeEnabled()
  // The section stays an unsaved draft change.
  await addPortalSection(page, 'Spaces')
  const count = page.locator('.section-settings .editor-field').filter({ has: page.getByText('Number of spaces', { exact: true }) })
  await expect(count).toBeVisible()
  for (const width of [881, 540, 390, 320, 1440]) {
    await page.setViewportSize({ width, height: 1042 })
    await count.scrollIntoViewIfNeeded()
    const spacing = await count.evaluate(el => {
      const field = el.getBoundingClientRect()
      const previous = el.previousElementSibling!.getBoundingClientRect()
      const next = el.nextElementSibling!.getBoundingClientRect()
      const label = el.querySelector('span')!.getBoundingClientRect()
      const control = el.querySelector('input')!.getBoundingClientRect()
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
