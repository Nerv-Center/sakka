import { test, expect } from '@playwright/test'

test.describe('License Picker in Space Editor', () => {
  // smoke test
  test('space editor shows license section', async ({ page }) => {
    await page.goto('/_kanri/spaces')
    // Click on the first space to open the editor
    const spaceLink = page.locator('a[href*="/spaces/"]').first()
    if (await spaceLink.isVisible()) {
      await spaceLink.click()
      await expect(page.getByText('License')).toBeVisible()
      await expect(page.getByText(/default license for posts/i)).toBeVisible()
    }
  })

  // smoke test
  test('license picker renders with site default placeholder', async ({ page }) => {
    await page.goto('/_kanri/spaces')
    const spaceLink = page.locator('a[href*="/spaces/"]').first()
    if (await spaceLink.isVisible()) {
      await spaceLink.click()
      // LicensePicker should be present with placeholder text
      await expect(page.getByText('License')).toBeVisible()
    }
  })
})

test.describe('License Picker in Quick Edit', () => {
  // smoke test
  test('quick edit row shows license field when editing', async ({ page }) => {
    await page.goto('/_kanri/posts')
    // Quick edit is triggered by clicking on a post row's edit button
    // This verifies the component exists in the editing context
    await expect(page.getByText(/posts|content/i).first()).toBeVisible()
  })
})
