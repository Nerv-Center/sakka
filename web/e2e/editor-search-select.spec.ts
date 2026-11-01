import { test, expect } from './fixtures'
import type { Page } from '@playwright/test'

test.describe('New-post modal SearchSelect', () => {
  // The SearchSelect drives the new-post modal's space/category pickers. These
  // open the modal but never confirm, so they create no posts.
  async function openModal(page: Page) {
    await page.goto('/_kanri/s/example/write')
    await page.getByTestId('kanri-write-new').click()
    await expect(page.getByRole('heading', { name: 'New post' })).toBeVisible({ timeout: 5_000 })
  }

  test('opens dropdown and shows options', async ({ page }) => {
    await openModal(page)
    // The space trigger button shows the pre-selected "Example"; open it.
    await page.getByRole('dialog', { name: 'New post', exact: true }).getByRole('button', { name: 'Example', exact: true }).click()
    const searchInput = page.getByPlaceholder('Search...')
    await expect(searchInput).toBeVisible({ timeout: 3_000 })
    await expect(page.getByRole('dialog', { name: 'New post', exact: true }).getByRole('option').first()).toBeVisible()
  })

  test('filters options by typing (No results)', async ({ page }) => {
    await openModal(page)
    await page.getByRole('dialog', { name: 'New post', exact: true }).getByRole('button', { name: 'Example', exact: true }).click()
    await page.getByPlaceholder('Search...').fill('zzz_nonexistent')
    await expect(page.getByText('No results')).toBeVisible()
  })

  test('category select opens once a space is scoped', async ({ page }) => {
    await openModal(page)
    await page.getByRole('button', { name: /Select category/ }).click()
    await expect(page.getByPlaceholder('Search...')).toBeVisible({ timeout: 3_000 })
  })

  test('Escape closes the dropdown without selecting', async ({ page }) => {
    await openModal(page)
    await page.getByRole('dialog', { name: 'New post', exact: true }).getByRole('button', { name: 'Example', exact: true }).click()
    const searchInput = page.getByPlaceholder('Search...')
    await expect(searchInput).toBeVisible({ timeout: 3_000 })
    await searchInput.press('Escape')
    await expect(searchInput).toHaveCount(0)
  })
})

