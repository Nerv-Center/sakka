import { test, expect } from './fixtures'

test('audit identities arrive from the API and are searchable by username', async ({ page, request, perWorkerServer }, testInfo) => {
  const response = await request.get('/api/admin/audit?limit=50')
  expect(response.ok()).toBe(true)
  const entries = await response.json() as Array<{ user_id: number | null; username?: string | null }>
  const accountEntries = entries.filter(entry => entry.user_id === perWorkerServer.adminId)
  expect(accountEntries.length).toBeGreaterThan(0)
  expect(accountEntries.every(entry => entry.username === 'e2e_admin')).toBe(true)

  await page.emulateMedia({ colorScheme: 'dark' })
  await page.goto('/_kanri/admin/logs?category=audit')
  await expect(page.getByRole('columnheader', { name: 'User / source', exact: true })).toBeVisible()
  await page.getByTestId('filter-search').fill('e2e_admin')
  const row = page.locator('[data-row-key]').first()
  await expect(row).toContainText('@e2e_admin')
  await row.getByRole('button').click()
  const detail = page.getByTestId('log-detail')
  await expect(detail).toContainText('User')
  await expect(detail).toContainText('@e2e_admin')
  await expect(detail).not.toContainText('user_id')
  await page.screenshot({ path: testInfo.outputPath('log-user-identity.png') })
})
