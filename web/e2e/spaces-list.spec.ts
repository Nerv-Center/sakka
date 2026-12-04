import { test, expect } from './fixtures'

test('spaces table opens a space from its row and its row menu, and lists a new space after a reload', async ({ page, request }) => {
  const name = `Table space ${Date.now()}`
  const created = await request.post('/api/spaces', { data: { name, space_type: 'blog' } })
  expect(created.ok(), await created.text()).toBe(true)
  const { slug } = await created.json()

  await page.goto('/_kanri/admin/spaces')
  await page.getByPlaceholder('Search spaces...').fill(slug)
  const row = page.locator('tr', { hasText: slug })
  await expect(row).toBeVisible()

  await row.getByRole('button', { name: 'Actions' }).click()
  await page.getByRole('menuitem', { name: 'Settings' }).click()
  await expect(page).toHaveURL(new RegExp(`/s/${slug}/settings$`))

  await page.goBack()
  await row.getByRole('button', { name: 'Actions' }).click()
  await page.getByRole('menuitem', { name: 'Customize' }).click()
  await expect(page).toHaveURL(new RegExp(`/s/${slug}/customize$`))

  await page.goBack()
  await row.getByText(name, { exact: true }).click()
  await expect(page).toHaveURL(new RegExp(`/s/${slug}(/overview)?$`))
})

test('a space created from the page is still listed after a reload', async ({ page }) => {
  const name = `Created table space ${Date.now()}`
  await page.goto('/_kanri/admin/spaces')
  await page.getByRole('button', { name: 'New space', exact: true }).click()
  await page.getByRole('textbox', { name: 'Name', exact: true }).fill(name)
  await page.getByRole('button', { name: 'Create', exact: true }).click()
  await expect(page.getByRole('textbox', { name: 'Name', exact: true })).toHaveCount(0)
  await page.reload()
  await page.getByPlaceholder('Search spaces...').fill(name)
  await expect(page.getByText(name, { exact: true })).toBeVisible()
})
