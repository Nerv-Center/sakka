import { test, expect, type Page } from './fixtures'

// The search field shows its spaces placeholder only while it has focus or text.
const search = (page: Page) => page.getByRole('main').getByRole('textbox', { name: 'Search...', exact: true })

test('spaces table opens a space from its row and its row menu', async ({ page, request }) => {
  const name = `Table space ${Date.now()}`
  const created = await request.post('/api/spaces', { data: { name, space_type: 'blog' } })
  expect(created.ok(), await created.text()).toBe(true)
  const { slug } = await created.json()

  await page.goto('/_kanri/admin/spaces')
  await search(page).fill(slug)
  const row = page.locator('tr', { hasText: slug })
  await expect(row).toBeVisible()

  await row.getByRole('button', { name: 'Actions' }).click()
  await page.getByRole('menuitem', { name: 'Settings' }).click()
  await expect(page).toHaveURL(new RegExp(`/s/${slug}/settings$`))

  await page.goBack()
  await search(page).fill(slug)
  await row.getByRole('button', { name: 'Actions' }).click()
  await page.getByRole('menuitem', { name: 'Customize' }).click()
  await expect(page).toHaveURL(new RegExp(`/s/${slug}/customize$`))

  await page.goBack()
  await search(page).fill(slug)
  await row.getByText(name, { exact: true }).click()
  await expect(page).toHaveURL(new RegExp(`/s/${slug}(/overview)?$`))
})

test('a space created from the page is still listed after a reload', async ({ page }) => {
  const name = `Created table space ${Date.now()}`
  await page.goto('/_kanri/admin/spaces')
  // The rail has a New space button too; this one is the page header's.
  await page.getByRole('main').getByRole('button', { name: 'New space', exact: true }).click()
  await page.getByRole('textbox', { name: 'Name', exact: true }).fill(name)
  await page.getByRole('button', { name: 'Create', exact: true }).click()
  await expect(page.getByRole('textbox', { name: 'Name', exact: true })).toHaveCount(0)
  await page.reload()
  await search(page).fill(name)
  await expect(page.getByText(name, { exact: true })).toBeVisible()
})
