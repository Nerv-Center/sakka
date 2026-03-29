import { test, expect } from '@playwright/test'

test.describe('Audit Log Page', () => {
  // smoke test
  test('navigates to audit log via sidebar', async ({ page }) => {
    await page.goto('/_kanri/')
    await page.getByRole('link', { name: 'Audit Log' }).click()
    await page.waitForURL('**/audit')
    await expect(page.getByRole('heading', { name: 'Audit Log' })).toBeVisible()
  })

  // smoke test
  test('shows audit table or empty state', async ({ page }) => {
    await page.goto('/_kanri/audit')
    // Either shows the DataTable column headers or the empty state
    const header = page.locator('th', { hasText: 'Action' })
    const empty = page.getByText(/no audit events/i)
    await expect(header.or(empty)).toBeVisible({ timeout: 5_000 })
  })

  // smoke test
  test('audit entries display action badges', async ({ page }) => {
    await page.goto('/_kanri/audit')
    // DataTable column headers: Action, Resource, IP, Time
    await expect(page.locator('th', { hasText: 'Action' })).toBeVisible()
    await expect(page.locator('th', { hasText: 'Resource' })).toBeVisible()
    await expect(page.locator('th', { hasText: 'Time' })).toBeVisible()
  })

  // smoke test
  test('shows page header with title', async ({ page }) => {
    await page.goto('/_kanri/audit')
    await expect(page.getByRole('heading', { name: 'Audit Log' })).toBeVisible()
  })

  test('audit log records login event', async ({ page }) => {
    await page.goto('/_kanri/audit')

    // Wait for the DataTable column header to appear
    await expect(page.locator('th', { hasText: 'Action' })).toBeVisible({ timeout: 5_000 })

    // At least one row must be present — the login from global-setup
    const firstRow = page.locator('table tbody tr').first()
    await expect(firstRow).toBeVisible({ timeout: 5_000 })

    // The first cell in each row is the action badge — it must not be empty
    const actionCell = firstRow.locator('td').first()
    await expect(actionCell).not.toBeEmpty()

    // The audit log should contain a user.login event from the E2E login
    await expect(page.locator('table tbody tr').filter({ hasText: 'user.login' }).first()).toBeVisible()
  })
})
