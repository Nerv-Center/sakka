import { test, expect, type APIRequestContext } from './fixtures'
import { resizeViewport } from './_helpers'

const url = '/_kanri/admin/settings/appearance'

async function resetAppearance(request: APIRequestContext) {
  expect((await request.patch('/api/settings/instance', { data: {
    'site.default_theme': 'vanilla-base', 'site.homepage_theme': '', 'site.posts_per_page': 10,
    'site.show_license_footer': true, 'site.show_license_badge': true,
  } })).ok()).toBe(true)
}

test.beforeEach(async ({ request }) => {
  await resetAppearance(request)
})

// Later specs on this server read these: the page size decides whether a
// category has pagination, and the footer setting whether a post shows its license.
test.afterEach(async ({ request }) => {
  await resetAppearance(request)
})

for (const theme of ['light', 'dark'] as const) {
  test(`appearance controls and menus fit narrow screens in ${theme}`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' })
    await page.goto(url)
    const panel = page.getByTestId('appearance-settings')
    const site = page.getByRole('button', { name: 'Site theme', exact: true })
    const homepage = page.getByRole('button', { name: 'Homepage theme', exact: true })
    await expect(site).toHaveText('Built-in (vanilla-base)')
    for (const width of [1280, 540, 390, 320]) {
      await resizeViewport(page, { width, height: 1100 })
      expect(await panel.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
      for (const control of await panel.locator('.select-trigger, .num-stepper .group').all()) {
        const box = await control.boundingBox()
        expect(box!.x).toBeGreaterThanOrEqual(0)
        expect(box!.x + box!.width).toBeLessThanOrEqual(width)
        expect(box!.height).toBeGreaterThanOrEqual(44)
      }
      const siteBox = await site.boundingBox()
      const homeBox = await homepage.boundingBox()
      expect(Math.abs(siteBox!.width - homeBox!.width)).toBeLessThanOrEqual(1)
      for (const picker of [site, homepage]) {
        await picker.click()
        const list = page.getByRole('listbox')
        await expect(list).toBeVisible()
        const box = await list.boundingBox()
        expect(box!.x + box!.width).toBeLessThanOrEqual(width)
        expect(await list.getByRole('option').first().evaluate(el => {
          const rect = el.getBoundingClientRect()
          return el.contains(document.elementFromPoint(rect.x + rect.width / 2, rect.y + rect.height / 2))
        })).toBe(true)
        await page.keyboard.press('Escape')
        await expect(picker).toBeFocused()
      }
      // Keep the license switch beside its label even in a narrow panel.
      const row = panel.locator('[data-setting-id="site.show_license_footer"]')
      const label = await row.locator(':scope > div').first().boundingBox()
      const toggle = await row.getByRole('switch').boundingBox()
      expect(toggle!.x).toBeGreaterThan(label!.x + label!.width)
      expect(toggle!.y).toBeGreaterThanOrEqual(label!.y)
      expect(toggle!.y + toggle!.height).toBeLessThanOrEqual(label!.y + label!.height + 1)
      if (width === 540 || width === 1280) {
        await page.getByRole('heading', { name: 'Appearance', exact: true }).scrollIntoViewIfNeeded()
        await page.screenshot({ path: testInfo.outputPath(`appearance-${theme}-${width}.png`) })
      }
    }
  })
}

test('license dependency preserves the badge, supports Undo and persists choices', async ({ page, request }) => {
  await page.goto(url)
  const footer = page.locator('[data-setting-id="site.show_license_footer"]')
  const badge = page.locator('[data-setting-id="site.show_license_badge"]')
  await expect(footer.getByRole('switch')).toBeChecked()
  await expect(badge.getByRole('switch')).toBeChecked()
  await footer.getByRole('switch').click()
  await expect(footer).toHaveAttribute('data-state', 'saved')
  await expect(badge.getByRole('switch')).toBeDisabled()
  await expect(badge.getByRole('switch')).toBeChecked()
  await expect(badge).toContainText('Your badge preference is kept.')
  let saved = await (await request.get('/api/settings/instance')).json()
  expect(saved.values['site.show_license_footer']).toBe(false)
  expect(saved.values['site.show_license_badge']).toBe(true)
  await footer.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect(badge.getByRole('switch')).toBeEnabled()
  await badge.getByRole('switch').click()
  await expect(badge).toHaveAttribute('data-state', 'saved')
  saved = await (await request.get('/api/settings/instance')).json()
  expect(saved.values['site.show_license_footer']).toBe(true)
  expect(saved.values['site.show_license_badge']).toBe(false)
  await page.reload()
  await expect(footer.getByRole('switch')).toBeChecked()
  await expect(badge.getByRole('switch')).not.toBeChecked()
})

test('theme and post count changes support keyboard selection, Undo and reload', async ({ page, request }) => {
  await page.goto(url)
  const home = page.locator('[data-setting-id="site.homepage_theme"]')
  const picker = home.getByRole('button', { name: 'Homepage theme', exact: true })
  await picker.click()
  await page.getByRole('combobox', { name: 'Homepage theme', exact: true }).fill('Built-in')
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('Enter')
  await expect(home).toHaveAttribute('data-state', 'saved')
  await expect(picker).toBeFocused()
  expect((await (await request.get('/api/settings/instance')).json()).values['site.homepage_theme']).toBe('vanilla-base')
  await home.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect(picker).toHaveText('Same as site theme')
  const count = page.locator('[data-setting-id="site.posts_per_page"]')
  await count.getByTestId('stepper-inc').click()
  await expect(count).toHaveAttribute('data-state', 'saved')
  await expect(count.getByRole('textbox')).toHaveValue('11')
  await page.reload()
  await expect(count.getByRole('textbox')).toHaveValue('11')
  await expect(picker).toHaveText('Same as site theme')
})

test('failed footer saves restore the switch and can retry', async ({ page }) => {
  await page.goto(url)
  let fail = true
  await page.route('**/api/settings/instance', route => {
    if (route.request().method() === 'PATCH' && fail) {
      fail = false
      return route.fulfill({ status: 503, json: { error: 'Appearance save unavailable' } })
    }
    return route.continue()
  })
  const row = page.locator('[data-setting-id="site.show_license_footer"]')
  const badge = page.locator('[data-setting-id="site.show_license_badge"] [role="switch"]')
  await row.getByRole('switch').click()
  await expect(row).toContainText('Appearance save unavailable')
  await expect(row.getByRole('switch')).toBeChecked()
  await expect(badge).toBeEnabled()
  await row.getByRole('button', { name: 'Retry', exact: true }).click()
  await expect(row.getByRole('switch')).not.toBeChecked()
  await expect(badge).toBeDisabled()
})
