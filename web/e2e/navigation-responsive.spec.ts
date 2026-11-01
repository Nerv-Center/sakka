import { test, expect } from './fixtures'

test('all workspace areas use the same narrow navigation layout', async ({ page }, testInfo) => {
  const routes = [
    '/admin/settings/identity', '/admin/settings/appearance', '/admin/settings/branding', '/admin/snippets',
    '/admin/settings/general', '/admin/users', '/admin/logs', '/admin/dashboard', '/admin/posts',
    '/s/example/customize', '/s/example/settings', '/s/example/overview',
  ]
  await page.emulateMedia({ colorScheme: 'dark', reducedMotion: 'reduce' })
  for (const route of routes) {
    await page.setViewportSize({ width: 900, height: 900 })
    await page.goto(`/_kanri${route}`)
    const nav = page.getByRole('navigation', { name: 'Section navigation', exact: true })
    const main = page.getByRole('main')
    await expect(nav).toBeVisible()
    for (const width of [900, 1280, 390, 320]) {
      await page.setViewportSize({ width, height: 900 })
      await expect.poll(async () => {
        const n = (await nav.boundingBox())!, m = (await main.boundingBox())!
        return width < 1100 ? Math.abs(m.x - n.x) < 2 && m.y >= n.y + n.height - 1
          : m.x >= n.x + n.width - 1 && Math.abs(m.y - n.y) < 2
      }, { message: `${route} at ${width}px` }).toBe(true)
      await expect.poll(() => nav.locator('[aria-current="page"]').evaluate(el => {
        const active = el.getBoundingClientRect(), bounds = el.closest('nav')!.getBoundingClientRect()
        return active.left >= bounds.left - 1 && active.right <= bounds.right + 1
      })).toBe(true)
      expect(await nav.evaluate(el => el.getBoundingClientRect().right <= window.innerWidth + 1)).toBe(true)
      if (width === 900 || width === 320) await expect(nav.locator('.kanri-subnav-sec:visible')).toHaveCount(0)
    }
    if (route === '/admin/settings/identity' || route === '/admin/logs') {
      await page.screenshot({ path: testInfo.outputPath(`${route.split('/').pop()}-320.png`) })
      await page.setViewportSize({ width: 900, height: 900 })
      await page.screenshot({ path: testInfo.outputPath(`${route.split('/').pop()}-900.png`) })
    }
  }
})

test('responsive navigation keeps focused drafts and keyboard destinations intact', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 })
  await page.goto('/_kanri/admin/settings/identity')
  const title = page.locator('[data-setting-id="site.title"] input')
  await title.fill('A draft retained through resizing')
  for (const width of [900, 390, 1280]) {
    await page.setViewportSize({ width, height: 900 })
    await expect(title).toHaveValue('A draft retained through resizing')
    await expect(title).toBeFocused()
  }
  await page.goto('/_kanri/admin/settings/git')
  await page.setViewportSize({ width: 390, height: 900 })
  const general = page.getByTestId('kanri-view-general')
  await general.focus()
  await expect(general).toBeInViewport()
  await page.keyboard.press('Enter')
  await expect(page).toHaveURL(/settings\/general$/)
  const publishing = page.getByTestId('kanri-view-content')
  await publishing.focus()
  await page.keyboard.press('Enter')
  await expect(page).toHaveURL(/settings\/content$/)
})

test('Layout keeps its full-width canvas while Portal shares the responsive navigation', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1000 })
  await page.goto('/_kanri/admin/layout')
  const nav = page.getByRole('navigation', { name: 'Section navigation', exact: true })
  const main = page.getByRole('main')
  const n = (await nav.boundingBox())!, m = (await main.boundingBox())!
  expect(m.y).toBeGreaterThanOrEqual(n.y + n.height - 1)
  expect(Math.abs(m.width - n.width)).toBeLessThan(2)
  await page.goto('/_kanri/admin/portal')
  await page.setViewportSize({ width: 900, height: 1000 })
  await expect.poll(async () => {
    const n = (await nav.boundingBox())!, m = (await main.boundingBox())!
    return m.y >= n.y + n.height - 1 && Math.abs(m.width - n.width) < 2
  }).toBe(true)
})
