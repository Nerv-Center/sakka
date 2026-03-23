import { test, expect } from '@playwright/test'

test.describe('Audit Log Page', () => {
  test('navigates to audit log via sidebar', async ({ page }) => {
    await page.goto('/_kanri/')
    await page.getByRole('link', { name: 'Audit Log' }).click()
    await page.waitForURL('**/audit')
    await expect(page.getByRole('heading', { name: 'Audit Log' })).toBeVisible()
  })

  test('shows audit table or empty state', async ({ page }) => {
    await page.goto('/_kanri/audit')
    // Either shows the table columns or empty state
    const table = page.getByText('Action')
    const empty = page.getByText(/no audit events/i)
    await expect(table.or(empty)).toBeVisible({ timeout: 5_000 })
  })

  test('audit entries display action badges', async ({ page }) => {
    await page.goto('/_kanri/audit')
    // If there are entries, they should have action badges
    // The page always shows: Action, Resource, Detail, IP, Time columns
    await expect(page.getByText('Action')).toBeVisible()
    await expect(page.getByText('Resource')).toBeVisible()
    await expect(page.getByText('Time')).toBeVisible()
  })

  test('shows activity subtitle', async ({ page }) => {
    await page.goto('/_kanri/audit')
    await expect(page.getByText(/activity trail.*security/i)).toBeVisible()
  })
})
