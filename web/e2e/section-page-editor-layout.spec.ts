import { test, expect } from './fixtures'
import { resizeViewport, smallTouchTargets } from './_helpers'

test('section page editor gives editor controls 44px touch targets on a phone', async ({ page }, testInfo) => {
  const slug = `e2e-gallery-touch-${Date.now()}`
  await page.request.delete(`/api/admin/pages/${slug}`).catch(() => {})
  const created = await page.request.post('/api/admin/pages', { data: { slug, title: 'Gallery touch', template: 'blank-sections' } })
  expect(created.ok()).toBe(true)
  try {
    await page.setViewportSize({ width: 1280, height: 900 })
    await page.goto(`/_kanri/admin/pages/${slug}`)
    await expect(page.getByRole('heading', { level: 1, name: 'Gallery touch' })).toBeVisible()

    // A gallery with one image shows the alt text field and its Decorative
    // image checkbox.
    await page.locator('.inspector-head').getByRole('button', { name: 'Add section' }).click()
    await page.getByRole('dialog', { name: 'Add section' }).getByRole('button', { name: 'Gallery', exact: true }).click()
    const images = page.locator('.collection').filter({ has: page.getByRole('heading', { name: 'Images', exact: true }) })
    await images.getByRole('button', { name: 'Add', exact: true }).click()
    const decorative = images.getByRole('checkbox', { name: 'Decorative image', exact: true })
    const alt = images.getByRole('textbox', { name: 'Alternative text', exact: true })

    const surface = page.locator('.kanri-surface')
    await surface.locator('details.band > summary').click()
    const color = surface.getByRole('textbox', { name: 'Background color', exact: true })
    for (const width of [390, 320]) {
      await resizeViewport(page, { width, height: 844 })
      await expect(decorative, `${width}px: Decorative image`).toBeVisible()
      await expect(alt, `${width}px: alt text`).toBeVisible()
      await expect(color, `${width}px: background color`).toBeVisible()
      expect(await smallTouchTargets(surface), `${width}px: controls smaller than 44px`).toEqual([])
      await page.screenshot({ path: testInfo.outputPath(`section-editor-gallery-${width}.png`) })
    }

    // The checkbox still works from its label: checking it empties and
    // disables the alt text field.
    await alt.fill('Market stall')
    await images.getByText('Decorative image', { exact: true }).click()
    await expect(decorative).toBeChecked()
    await expect(alt).toHaveValue('')
    await expect(alt).toBeDisabled()
  } finally {
    await page.request.delete(`/api/admin/pages/${slug}`)
  }
})
