import { test, expect } from './fixtures'
import { resizeViewport } from './_helpers'

const url = '/_kanri/admin/settings/identity'
let instanceBefore: Record<string, unknown>
test.beforeEach(async ({ request }) => {
  const instance = await (await request.get('/api/settings/instance')).json()
  const keys = ['site.title', 'site.description', 'site.locale', 'site.date_format']
  instanceBefore = Object.fromEntries(keys.map(key => [key, instance.values[key]]))
  expect((await request.patch('/api/settings/instance', { data: {
    'site.title': 'A small publication', 'site.description': 'Notes, projects and everyday discoveries.',
    'site.locale': 'da-DK', 'site.date_format': 'short',
  } })).ok()).toBe(true)
})
test.afterEach(async ({ request }) => {
  expect((await request.patch('/api/settings/instance', { data: instanceBefore })).ok()).toBe(true)
})

for (const theme of ['light', 'dark'] as const) {
  test(`identity controls and menus fit narrow screens in ${theme}`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' })
    await page.goto(url)
    const panel = page.getByTestId('identity-settings')
    await expect(page.getByTestId('identity-date-example')).toHaveText('19. feb. 2026')
    const localePicker = page.getByRole('button', { name: 'Language & region', exact: true })
    const datePicker = page.getByRole('button', { name: 'Date style', exact: true })
    for (const width of [1280, 540, 390, 320]) {
      await resizeViewport(page, { width, height: 1100 })
      expect(await panel.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
      for (const control of await panel.locator('input.input-base, textarea, .select-trigger').all()) {
        const box = await control.boundingBox()
        expect(box!.x).toBeGreaterThanOrEqual(0)
        expect(box!.x + box!.width).toBeLessThanOrEqual(width)
        expect(box!.height).toBeGreaterThanOrEqual(44)
      }
      const title = await panel.locator('[data-setting-id="site.title"] input').boundingBox()
      const description = await panel.locator('textarea').boundingBox()
      expect(Math.abs(title!.width - description!.width)).toBeLessThanOrEqual(1)
      for (const picker of [localePicker, datePicker]) {
        await picker.click()
        const list = page.getByRole('listbox')
        await expect(list).toBeVisible()
        const box = await list.boundingBox()
        expect(box!.x + box!.width).toBeLessThanOrEqual(width)
        // The popup must remain above subsequent fields and the preview.
        expect(await list.getByRole('option').first().evaluate(el => {
          const box = el.getBoundingClientRect()
          return el.contains(document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2))
        })).toBe(true)
        await page.keyboard.press('Escape')
        await expect(picker).toBeFocused()
      }
      if (width === 540 || width === 1280) {
        await page.getByRole('heading', { name: 'Identity & language', exact: true }).scrollIntoViewIfNeeded()
        await page.screenshot({ path: testInfo.outputPath(`identity-${theme}-${width}.png`) })
      }
    }
  })
}

test('locale and style changes update real examples, support Undo, and survive reload', async ({ page, request }) => {
  await page.goto(url)
  const localeRow = page.locator('[data-setting-id="site.locale"]')
  const localePicker = localeRow.getByRole('button', { name: 'Language & region', exact: true })
  const preview = page.getByTestId('identity-date-example')
  await localePicker.click()
  await page.getByRole('combobox', { name: 'Language & region', exact: true }).fill('English (UK)')
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('Enter')
  await expect(localeRow).toHaveAttribute('data-state', 'saved')
  await expect(localePicker).toBeFocused()
  await expect(preview).toHaveText('19 Feb 2026')
  await localeRow.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect(preview).toHaveText('19. feb. 2026')

  const styleRow = page.locator('[data-setting-id="site.date_format"]')
  const stylePicker = styleRow.getByRole('button', { name: 'Date style', exact: true })
  await stylePicker.click()
  await expect(page.getByRole('option', { name: 'Long 19. februar 2026', exact: true })).toBeVisible()
  await page.keyboard.press('End')
  await page.keyboard.press('Enter')
  await expect(styleRow).toHaveAttribute('data-state', 'saved')
  await expect(preview).toHaveText('2026-02-19')
  const saved = await (await request.get('/api/settings/instance')).json()
  expect(saved.values['site.locale']).toBe('da-DK')
  expect(saved.values['site.date_format']).toBe('iso')
  await page.reload()
  await expect(stylePicker).toHaveText('ISO')
  await expect(preview).toHaveText('2026-02-19')
})

test('failed locale changes retain the saved date example and can retry', async ({ page }) => {
  await page.goto(url)
  let fail = true
  await page.route('**/api/settings/instance', route => {
    if (route.request().method() === 'PATCH' && fail) {
      fail = false
      return route.fulfill({ status: 503, json: { error: 'Locale save unavailable' } })
    }
    return route.continue()
  })
  const row = page.locator('[data-setting-id="site.locale"]')
  const picker = row.getByRole('button', { name: 'Language & region', exact: true })
  await picker.click()
  await page.getByRole('combobox', { name: 'Language & region', exact: true }).fill('English (US)')
  await page.getByRole('option', { name: 'English (US)', exact: true }).click()
  await expect(row).toContainText('Locale save unavailable')
  await expect(picker).toHaveText('Dansk')
  await expect(page.getByTestId('identity-date-example')).toHaveText('19. feb. 2026')
  await row.getByRole('button', { name: 'Retry', exact: true }).click()
  await expect(row).toHaveAttribute('data-state', 'saved')
  await expect(page.getByTestId('identity-date-example')).toHaveText('Feb 19, 2026')
})
