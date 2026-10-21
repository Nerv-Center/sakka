import { test, expect } from './fixtures'

for (const route of ['/admin/portal']) {
  test(`${route} keeps Add section reachable and takes focus to the new section`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: 'dark', reducedMotion: 'reduce' })
    await page.setViewportSize({ width: 1101, height: 1042 })
    await page.goto(`/_kanri${route}`)
    const controls = page.getByTestId('editor-controls')
    const add = page.getByRole('button', { name: 'Add section', exact: true })
    await expect(add).toBeVisible()
    const before = await page.getByTestId('portal-section-row').count()
    const kind = route === '/admin/portal' ? 'text' : 'posts'
    for (let i = 0; i < 3; i++) {
      await add.click()
      const dialog = page.getByRole('dialog', { name: 'Add section', exact: true })
      await expect(dialog).toBeVisible()
      await dialog.getByTestId(`portal-add-${kind}`).click()
      await expect(dialog).toBeHidden()
      await expect(page.getByTestId('portal-section-row')).toHaveCount(before + i + 1)
      const row = page.getByTestId('portal-section-row').last()
      await expect(row).toBeFocused()
      await expect.poll(async () => {
        const r = (await row.boundingBox())!, s = (await page.getByTestId('portal-section-scroll').boundingBox())!
        return r.y >= s.y - 1 && r.y < s.y + s.height - 30
      }).toBe(true)
      await expect(add).toBeInViewport()
    }
    for (const width of [1440, 1101, 900, 390, 320]) {
      await page.setViewportSize({ width, height: 1042 })
      const scroller = page.getByTestId('portal-section-scroll')
      await scroller.evaluate(el => { el.scrollTop = el.scrollHeight })
      await expect(add).toBeInViewport()
      const a = (await add.boundingBox())!, s = (await scroller.boundingBox())!
      expect(a.y + a.height).toBeLessThanOrEqual(s.y + 1)
      expect(a.width).toBeGreaterThanOrEqual(44)
      expect(a.height).toBeGreaterThanOrEqual(44)
      expect(await controls.evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
      await add.focus()
      await page.keyboard.press('Enter')
      const dialog = page.getByRole('dialog', { name: 'Add section', exact: true })
      await expect(dialog).toBeVisible()
      await expect.poll(() => dialog.evaluate(el => el.contains(document.activeElement))).toBe(true)
      const d = (await dialog.boundingBox())!
      expect(d.x).toBeGreaterThanOrEqual(0)
      expect(d.x + d.width).toBeLessThanOrEqual(width)
      if (width === 320 || width === 1101) await page.screenshot({ path: testInfo.outputPath(`add-picker-${width}.png`) })
      await page.keyboard.press('Escape')
      await expect(dialog).toBeHidden()
      await expect(add).toBeFocused()
      if (width === 320 || width === 1101) await page.screenshot({ path: testInfo.outputPath(`add-toolbar-${width}.png`) })
    }
    await expect(page.getByTestId('portal-section-row')).toHaveCount(before + 3)
  })
}

for (const colorScheme of ['light', 'dark'] as const) {
  test(`shared Portal keeps Add section reachable and manages focus in ${colorScheme} mode`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme, reducedMotion: 'reduce' })
    await page.setViewportSize({ width: 1101, height: 1042 })
    await page.goto('/_kanri/s/example/portal')
    const controls = page.locator('.inspector')
    const header = controls.locator('.inspector-head')
    const add = header.getByRole('button', { name: 'Add section', exact: true })
    const name = controls.getByRole('textbox', { name: 'Name', exact: true })
    await expect(add).toBeVisible()
    for (let i = 0; i < 3; i++) {
      await add.click()
      const dialog = page.getByRole('dialog', { name: 'Add section', exact: true })
      await dialog.getByRole('button', { name: 'Hero', exact: true }).click()
      await expect(dialog).toBeHidden()
      await expect(name).toBeFocused()
      await expect(name).toBeInViewport()
      await name.fill(`Hero ${i + 1}`)
    }
    for (const width of [1440, 1101, 900, 390, 320]) {
      await page.setViewportSize({ width, height: 1042 })
      await controls.evaluate(el => { el.scrollTop = el.scrollHeight })
      await expect(add).toBeInViewport()
      const a = (await add.boundingBox())!, s = (await controls.boundingBox())!
      expect(a.y).toBeGreaterThanOrEqual(s.y)
      expect(a.y + a.height).toBeLessThanOrEqual(s.y + 80)
      expect(a.width).toBeGreaterThanOrEqual(44)
      expect(a.height).toBeGreaterThanOrEqual(44)
      expect(await controls.evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
      await add.focus()
      await page.keyboard.press('Enter')
      const dialog = page.getByRole('dialog', { name: 'Add section', exact: true })
      await expect(dialog).toBeVisible()
      await expect.poll(() => dialog.evaluate(el => el.contains(document.activeElement))).toBe(true)
      const d = (await dialog.boundingBox())!
      expect(d.x).toBeGreaterThanOrEqual(0)
      expect(d.x + d.width).toBeLessThanOrEqual(width)
      await page.keyboard.press('Escape')
      await expect(dialog).toBeHidden()
      await expect(add).toBeFocused()
      if (width === 390 || width === 1101) await page.screenshot({ path: testInfo.outputPath(`shared-toolbar-${colorScheme}-${width}.png`) })
    }
    await expect(controls.locator('.desktop-outline .section-name').filter({ hasText: /^Hero [123]$/ })).toHaveCount(3)
  })
}
