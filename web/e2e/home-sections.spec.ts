import { test, expect } from '@playwright/test'

test.describe('Home Sections', () => {
  test('loads home sections page', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/home-sections')
    await expect(page.getByRole('heading', { name: 'Home Page' })).toBeVisible()
    await expect(page.getByText(/Editing homepage|Configure the sections/)).toBeVisible()
  })

  test('shows add section buttons for available types', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/home-sections')
    await expect(page.getByRole('heading', { name: 'Home Page' })).toBeVisible()

    // Section type labels from the backend
    await expect(page.locator('.add-section-btn', { hasText: 'Hero Banner' })).toBeVisible()
    await expect(page.locator('.add-section-btn', { hasText: 'Recent Posts' })).toBeVisible()
    await expect(page.locator('.add-section-btn', { hasText: 'Text Block' })).toBeVisible()
  })

  test('add section creates a new card', async ({ page }) => {
    await page.goto('/_kanri/home-sections')
    await expect(page.getByRole('heading', { name: 'Home Page' })).toBeVisible()

    const cardsBefore = await page.locator('.section-card').count()

    await page.locator('.add-section-btn', { hasText: 'Text Block' }).click()

    await expect(page.locator('.section-card')).toHaveCount(cardsBefore + 1)
    await expect(page.locator('.section-type-badge', { hasText: 'Text Block' })).toBeVisible()

    // Save and verify persistence
    await expect(page.getByRole('button', { name: 'Save' })).toBeEnabled()
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByRole('button', { name: 'Save' })).toBeDisabled()

    await page.reload()
    await expect(page.locator('.section-card')).toHaveCount(cardsBefore + 1)

    // Cleanup: remove and save
    const removeButtons = page.locator('[title="Remove"]')
    await removeButtons.last().click()
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByRole('button', { name: 'Save' })).toBeDisabled()
  })

  test('remove section removes the card', async ({ page }) => {
    await page.goto('/_kanri/home-sections')
    await expect(page.getByRole('heading', { name: 'Home Page' })).toBeVisible()

    // Add a section first and persist it
    await page.locator('.add-section-btn', { hasText: 'Text Block' }).click()
    const countAfterAdd = await page.locator('.section-card').count()
    expect(countAfterAdd).toBeGreaterThan(0)
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByRole('button', { name: 'Save' })).toBeDisabled()

    // Remove the last section
    const removeButtons = page.locator('[title="Remove"]')
    await removeButtons.last().click()

    await expect(page.locator('.section-card')).toHaveCount(countAfterAdd - 1)

    // Save the removal and verify persistence
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByRole('button', { name: 'Save' })).toBeDisabled()

    await page.reload()
    await expect(page.locator('.section-card')).toHaveCount(countAfterAdd - 1)
  })

  test('save button disabled when no changes', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/home-sections')
    await expect(page.getByRole('heading', { name: 'Home Page' })).toBeVisible()

    await expect(page.getByRole('button', { name: 'Save' })).toBeDisabled()
  })

  test('add section and save persists', async ({ page }) => {
    await page.goto('/_kanri/home-sections')
    await expect(page.getByRole('heading', { name: 'Home Page' })).toBeVisible()

    const countBefore = await page.locator('.section-card').count()

    // Add a Text Block section
    await page.locator('.add-section-btn', { hasText: 'Text Block' }).click()
    await expect(page.locator('.section-card')).toHaveCount(countBefore + 1)

    // Save
    await expect(page.getByRole('button', { name: 'Save' })).toBeEnabled()
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByRole('button', { name: 'Save' })).toBeDisabled()

    // Reload and verify persistence
    await page.reload()
    await expect(page.getByRole('heading', { name: 'Home Page' })).toBeVisible()
    await expect(page.locator('.section-card')).toHaveCount(countBefore + 1)
    await expect(page.locator('.section-type-badge', { hasText: 'Text Block' }).last()).toBeVisible()

    // Clean up: remove the added section and save
    const removeButtons = page.locator('[title="Remove"]')
    await removeButtons.last().click()
    await expect(page.locator('.section-card')).toHaveCount(countBefore)
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByRole('button', { name: 'Save' })).toBeDisabled()
  })

  test('reorder sections with move buttons', async ({ page }) => {
    await page.goto('/_kanri/home-sections')
    await expect(page.getByRole('heading', { name: 'Home Page' })).toBeVisible()

    const countBefore = await page.locator('.section-card').count()

    // Add two sections of different types
    await page.locator('.add-section-btn', { hasText: 'Hero Banner' }).click()
    await page.locator('.add-section-btn', { hasText: 'Text Block' }).click()
    await expect(page.locator('.section-card')).toHaveCount(countBefore + 2)

    // Get badges of the last two cards
    const badges = page.locator('.section-type-badge')
    const firstIdx = countBefore
    const secondIdx = countBefore + 1

    await expect(badges.nth(firstIdx)).toHaveText('Hero Banner')
    await expect(badges.nth(secondIdx)).toHaveText('Text Block')

    // Move the last card (Text Block) up
    const moveUpButtons = page.locator('[title="Move up"]')
    await moveUpButtons.nth(secondIdx).click()

    // Verify order swapped
    await expect(badges.nth(firstIdx)).toHaveText('Text Block')
    await expect(badges.nth(secondIdx)).toHaveText('Hero Banner')

    // Save and verify order persisted after reload
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByRole('button', { name: 'Save' })).toBeDisabled()

    await page.reload()
    await expect(page.getByRole('heading', { name: 'Home Page' })).toBeVisible()
    const reloadedBadges = page.locator('.section-type-badge')
    await expect(reloadedBadges.nth(firstIdx)).toHaveText('Text Block')
    await expect(reloadedBadges.nth(secondIdx)).toHaveText('Hero Banner')

    // Clean up: remove both added sections and save
    await page.locator('[title="Remove"]').nth(secondIdx).click()
    await page.locator('[title="Remove"]').nth(firstIdx).click()
    await expect(page.locator('.section-card')).toHaveCount(countBefore)
    await page.getByRole('button', { name: 'Save' }).click()
    await expect(page.getByRole('button', { name: 'Save' })).toBeDisabled()
  })
})
