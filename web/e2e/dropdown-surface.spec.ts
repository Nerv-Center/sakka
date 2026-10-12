import { test, expect } from './fixtures'

test('dropdown menus keep a visible surface over cards in light and dark themes', async ({ page }, testInfo) => {
  for (const colorScheme of ['dark', 'light'] as const) {
    await page.emulateMedia({ colorScheme })
    await page.goto('/_kanri/admin/settings/space-permissions')
    await page.getByRole('button', { name: 'Space', exact: true }).click()
    const spaceMenu = page.locator('#policy-space > .absolute')
    await expect(spaceMenu).toBeVisible()
    await expect(spaceMenu).toHaveCSS('border-top-style', 'solid')
    await expect(spaceMenu).toHaveCSS('border-top-width', '1px')
    await expect(spaceMenu).not.toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
    expect(await spaceMenu.evaluate(el => {
      const r = el.getBoundingClientRect()
      return el.contains(document.elementFromPoint(r.x + r.width / 2, r.bottom - 10))
    })).toBe(true)
    const search = spaceMenu.getByPlaceholder('Search...')
    await search.fill('Example')
    const foreground = await spaceMenu.evaluate(el => getComputedStyle(el).color)
    await expect(search).toHaveCSS('color', foreground)
    await expect(search).toHaveCSS('caret-color', foreground)
    await expect(spaceMenu).toHaveCSS('opacity', '1')
    await page.screenshot({ path: testInfo.outputPath(`space-dropdown-${colorScheme}.png`) })
    await spaceMenu.getByText('Example', { exact: true }).click()
    await expect(spaceMenu).toHaveCount(0)

    // Logs uses the other shared popup controls: multi-select and option-select.
    await page.goto('/_kanri/admin/logs')
    for (const index of [0, 1]) {
      const trigger = page.locator('main .select-trigger').nth(index)
      await trigger.click()
      const menu = trigger.locator('..').locator(':scope > .absolute')
      await expect(menu).toBeVisible()
      await expect(menu).toHaveCSS('border-top-style', 'solid')
      await expect(menu).toHaveCSS('border-top-width', '1px')
      await expect(menu).not.toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
      await trigger.click()
      await expect(menu).toHaveCount(0)
    }
  }
})
