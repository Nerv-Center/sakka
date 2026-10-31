import { test, expect } from './fixtures'
import { rebuild } from './_build'

// The search box on a directory page filters its space cards by name and
// description. The seed has one blog, so the test adds a second one.

test.describe('Directory search', () => {
  let slug = ''
  const name = `Zebra Directory ${Date.now()}`

  test.beforeAll(async ({ request }) => {
    const created = await request.post('/api/spaces', { data: { name, space_type: 'blog', visibility: 'public' } })
    expect(created.ok(), await created.text()).toBe(true)
    slug = (await created.json()).slug
    await rebuild(request)
  })

  test.afterAll(async ({ request }) => {
    if (!slug) return
    await request.delete(`/api/spaces/${slug}`)
    await rebuild(request)
  })

  test('directory_search_filters_cards', async ({ page }) => {
    await page.goto(`/blogs/?_cb=${Date.now()}`, { waitUntil: 'load' })
    const cards = page.locator('.dir-grid > a')
    const zebra = cards.filter({ hasText: name })
    const example = cards.filter({ hasText: 'Example' })
    await expect(zebra).toBeVisible()
    await expect(example).toBeVisible()

    await page.locator('.dir-search-input').fill('zebra directory')
    await expect(example).toBeHidden()
    await expect(zebra).toBeVisible()
    await expect(page.locator('.dir-count')).toHaveText(/^1 of \d+ blogs$/)

    await page.locator('.dir-search-input').fill('')
    await expect(example).toBeVisible()
  })

  // A child theme may ship the directory markup with the standard names only.
  test('directory_count_updates_with_standard_names_only', async ({ page }) => {
    await page.route('**/blogs/?_cb=*', async (route) => {
      const response = await route.fetch()
      const body = (await response.text()).replaceAll('dir-count ', '')
      await route.fulfill({ response, body })
    })
    await page.goto(`/blogs/?_cb=${Date.now()}`, { waitUntil: 'load' })
    await expect(page.locator('.dir-count')).toHaveCount(0)
    await page.locator('.dir-search-input').fill('zebra directory')
    await expect(page.locator('.sakka-directory-count')).toHaveText(/^1 of \d+ blogs$/)
  })
})
