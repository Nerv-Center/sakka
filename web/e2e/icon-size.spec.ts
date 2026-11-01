import { test, expect, type Page, type Locator } from './fixtures'
import { blankIcons } from './_helpers'

// Each screen has a button or link that is not a flex container and holds an
// icon before its label. Such an icon has no size unless the icon class sets a
// display.
const SCREENS: { name: string; path: string; control: (page: Page) => Locator }[] = [
  { name: 'Pages', path: '/admin/pages', control: page => page.getByRole('button', { name: 'New page', exact: true }) },
  { name: 'Users', path: '/admin/users', control: page => page.getByRole('link', { name: 'Invite User', exact: true }) },
  { name: 'Authentication', path: '/admin/settings/security', control: page => page.getByRole('button', { name: 'Add override', exact: true }) },
  { name: 'Space pages', path: '/s/example/pages', control: page => page.getByTestId('new-space-page') },
  { name: 'Space navigation', path: '/s/example/navigation', control: page => page.locator('button.add-link') },
]

for (const screen of SCREENS) {
  test(`${screen.name} draws every icon on desktop and phone`, async ({ page }) => {
    for (const width of [1280, 390]) {
      await page.setViewportSize({ width, height: width < 800 ? 844 : 900 })
      await page.goto(`/_kanri${screen.path}`)
      // toBeVisible needs a non-empty box, so it fails for an icon with no size.
      await expect(screen.control(page).locator('[class^="i-"], [class*=" i-"]')).toBeVisible()
      expect(await blankIcons(page.locator('body')), `${width}px: icons with no size`).toEqual([])
    }
  })
}
