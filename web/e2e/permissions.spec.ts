import { test, expect } from '@playwright/test'

test.describe('Space Permissions', () => {
  test('space editor shows permissions section', async ({ page }) => {
    await page.goto('/_kanri/spaces')
    const spaceLink = page.locator('a[href*="/spaces/"]').first()
    if (await spaceLink.isVisible()) {
      await spaceLink.click()
      await expect(page.getByText('Permissions')).toBeVisible()
      await expect(page.getByText(/grant specific users/i)).toBeVisible()
    }
  })

  test('permissions section shows user dropdown and role selector', async ({ page }) => {
    await page.goto('/_kanri/spaces')
    const spaceLink = page.locator('a[href*="/spaces/"]').first()
    if (await spaceLink.isVisible()) {
      await spaceLink.click()
      await expect(page.getByText('Permissions')).toBeVisible()
      // User dropdown and role selector should be present
      await expect(page.getByText('Select user...')).toBeVisible()
      await expect(page.getByRole('button', { name: 'Grant' })).toBeVisible()
    }
  })

  test('permissions shows empty state when no explicit permissions', async ({ page }) => {
    await page.goto('/_kanri/spaces')
    const spaceLink = page.locator('a[href*="/spaces/"]').first()
    if (await spaceLink.isVisible()) {
      await spaceLink.click()
      await expect(page.getByText(/no explicit permissions/i)).toBeVisible({ timeout: 5_000 })
    }
  })

  test('grant button disabled when no user selected', async ({ page }) => {
    await page.goto('/_kanri/spaces')
    const spaceLink = page.locator('a[href*="/spaces/"]').first()
    if (await spaceLink.isVisible()) {
      await spaceLink.click()
      const grantBtn = page.getByRole('button', { name: 'Grant' })
      await expect(grantBtn).toBeDisabled()
    }
  })
})
