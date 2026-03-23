import { test, expect } from '@playwright/test'

test.describe('Users Page', () => {
  test('navigates to users via sidebar', async ({ page }) => {
    await page.goto('/_kanri/')
    await page.getByRole('link', { name: 'Users' }).click()
    await page.waitForURL('**/users')
    await expect(page.getByRole('heading', { name: 'Users' })).toBeVisible()
  })

  test('shows user table with columns', async ({ page }) => {
    await page.goto('/_kanri/users')
    await expect(page.getByText('Username')).toBeVisible()
    await expect(page.getByText('Role')).toBeVisible()
    await expect(page.getByText('Email')).toBeVisible()
    await expect(page.getByText('Created')).toBeVisible()
  })

  test('displays the e2e admin user', async ({ page }) => {
    await page.goto('/_kanri/users')
    await expect(page.getByText('e2e_admin')).toBeVisible({ timeout: 5_000 })
  })

  test('role dropdown shows available roles', async ({ page }) => {
    await page.goto('/_kanri/users')
    await expect(page.getByText('e2e_admin')).toBeVisible({ timeout: 5_000 })
    const roleSelect = page.locator('select').first()
    await expect(roleSelect).toBeVisible()
    // Should have admin, moderator, editor, author, viewer
    const options = roleSelect.locator('option')
    await expect(options).toHaveCount(5)
  })

  test('delete button visible for users', async ({ page }) => {
    await page.goto('/_kanri/users')
    await expect(page.getByText('e2e_admin')).toBeVisible({ timeout: 5_000 })
    // Delete button should exist (but we won't click it on the only admin)
    await expect(page.getByText('Delete').first()).toBeVisible()
  })
})
