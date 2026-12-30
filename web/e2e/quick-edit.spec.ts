import { test, expect, type Page } from './fixtures'

/**
 * Quick Edit tests — mock API to avoid auth/contention issues.
 * Tests UI interactions: open edit row, cancel, escape, navigate to editor.
 */

const SLUG = 'quick-edit-test'

// Contract-complete PostEntry — the shape the engine actually serves from
// /api/posts/readable (see engine PostEntry/PostInfo). content_type is a
// required field on that contract; the mock must carry it, since the release
// build validates this response at the api boundary. parent_category and
// parent_slug are optional and omitted here (a top-level post).
function makePostEntry() {
  return {
    space: 'example', category: 'general', slug: SLUG,
    title: 'Quick Edit Test', summary: null, tags: ['test-tag'],
    date: '2026-01-01', draft: false, content_type: 'post', publish_at: null,
    visibility: 'public', sticky: false, license: null,
    cover: null, modified: null,
  }
}

async function mockPostsList(page: Page) {
  // /_kanri/posts 301-redirects to /admin/posts, where the scope-aware
  // PostsPanel (no space scope) loads the cross-space readable set from
  // /api/posts/readable, in pages — so that's the endpoint to stub. A page
  // with fewer posts than were asked for is the last one.
  await page.route(/\/api\/posts\/readable\?/, route => {
    if (route.request().method() === 'GET') {
      return route.fulfill({
        status: 200, contentType: 'application/json',
        body: JSON.stringify([makePostEntry()]),
      })
    }
    return route.fallback()
  })
}

async function openQuickEdit(page: Page) {
  await mockPostsList(page)
  await page.goto('/_kanri/posts')
  await expect(page.getByText('Quick Edit Test')).toBeVisible({ timeout: 10_000 })

  const row = page.locator('tr', { has: page.getByText('Quick Edit Test', { exact: true }) })
  await row.getByRole('button', { name: 'Actions for Quick Edit Test', exact: true }).click()
  await page.getByRole('button', { name: 'Quick edit', exact: true }).click()
}

function quickEditTitleInput(page: Page) {
  return page.getByRole('textbox', { name: 'Title', exact: true })
}

test.describe('Quick Edit', () => {
  test('row action menu opens inline edit row', async ({ page }) => {
    await openQuickEdit(page)

    const titleInput = quickEditTitleInput(page)
    await expect(titleInput).toHaveValue('Quick Edit Test')

    await expect(page.getByRole('button', { name: 'Save' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Cancel' })).toBeVisible()
    await expect(page.getByText('Open full editor')).toBeVisible()
  })

  test('cancel closes edit row without saving', async ({ page }) => {
    await openQuickEdit(page)

    const titleInput = quickEditTitleInput(page)
    await titleInput.clear()
    await titleInput.fill('Should Not Save')

    await page.getByRole('button', { name: 'Cancel' }).click()

    await expect(page.getByRole('button', { name: 'Cancel' })).not.toBeVisible()
    await expect(page.getByText('Quick Edit Test')).toBeVisible()
    await expect(page.getByText('Should Not Save')).not.toBeVisible()
  })

  test('escape key closes edit row', async ({ page }) => {
    await openQuickEdit(page)
    await expect(page.getByRole('button', { name: 'Save' })).toBeVisible()

    await page.keyboard.press('Escape')

    await expect(page.getByRole('button', { name: 'Save' })).not.toBeVisible({ timeout: 10_000 })
  })

  test('open full editor link navigates to editor', async ({ page }) => {
    await openQuickEdit(page)

    await page.getByText('Open full editor').click()

    // The link opens the full writing view.
    await expect(page).toHaveURL(new RegExp(`/_kanri/write/example/general/${SLUG}`))
  })
})
