import { test, expect } from './fixtures'
import { seedPost, deletePost } from './_helpers'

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
      // The multi-select renders its menu only while open; the option select keeps its list in the page and shows it as a popover.
      const menu = index === 0 ? trigger.locator('..').locator(':scope > .absolute') : trigger.locator('..').locator(':scope > [role="listbox"]')
      await expect(menu).toBeVisible()
      await expect(menu).toHaveCSS('border-top-style', 'solid')
      await expect(menu).toHaveCSS('border-top-width', '1px')
      await expect(menu).not.toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
      await trigger.click()
      await (index === 0 ? expect(menu).toHaveCount(0) : expect(menu).toBeHidden())
    }
  }
})

test('a row actions menu opens below its trigger, keeps its look and closes on Escape, a second press and a press outside', async ({ page }) => {
  const slug = `row-menu-${Date.now()}`
  await seedPost(slug, 'Row Menu Post')
  try {
    await page.goto('/_kanri/posts')
    const trigger = page.getByRole('button', { name: 'Actions for Row Menu Post' })
    const menu = page.getByRole('dialog', { name: 'Actions for Row Menu Post' })
    await trigger.click()
    await expect(menu).toBeVisible()
    await expect(trigger).toHaveAttribute('aria-expanded', 'true')
    await expect(menu.getByRole('button', { name: 'Quick edit' })).toBeFocused()
    await expect(menu).toHaveCSS('padding-top', '6px')
    await expect(menu).toHaveCSS('border-top-width', '1px')
    await expect(menu).toHaveCSS('border-top-left-radius', '8px')
    await expect(menu).toHaveCSS('box-shadow', 'rgba(0, 0, 0, 0.2) 0px 8px 28px 0px')
    await expect(menu).toHaveCSS('opacity', '1')
    // Below the trigger, right edges lined up, 6 px apart.
    const box = async () => {
      const [t, m] = [await trigger.boundingBox(), await menu.boundingBox()]
      return { gap: Math.round(m!.y - (t!.y + t!.height)), right: Math.round(m!.x + m!.width - (t!.x + t!.width)) }
    }
    expect(await box()).toEqual({ gap: 6, right: 0 })

    await page.keyboard.press('ArrowDown')
    await expect(menu.getByRole('button', { name: 'Move', exact: true })).toBeFocused()
    await page.keyboard.press('Escape')
    await expect(menu).toBeHidden()
    await expect(trigger).toBeFocused()
    await expect(trigger).toHaveAttribute('aria-expanded', 'false')

    // A second press on the trigger closes the menu and leaves it closed.
    await trigger.click()
    await expect(menu).toBeVisible()
    await trigger.click()
    await expect(menu).toBeHidden()
    await page.waitForTimeout(300)
    await expect(menu).toBeHidden()

    await trigger.click()
    await expect(menu).toBeVisible()
    await page.getByRole('heading', { level: 1 }).first().click()
    await expect(menu).toBeHidden()

    // A resize keeps it open next to the trigger.
    await trigger.click()
    await expect(menu).toBeVisible()
    const size = page.viewportSize()!
    await page.setViewportSize({ width: size.width - 40, height: size.height })
    await expect(menu).toBeVisible()
    await expect.poll(box).toEqual({ gap: 6, right: 0 })
  } finally {
    await deletePost(slug)
  }
})
