import { test, expect } from './fixtures'
import { apiFetch, seedPost, deletePost } from './_helpers'
import { PUBLICATION_SHOWN } from './support/post-page'

// Category CRUD lives on the instance-admin space console at
// /admin/spaces/:slug (the SpaceEditorPage). The storageState session is the
// bootstrap admin, so the admin-gated page loads. Category endpoints are under
// /api/spaces/<space>/categories; per-space posts under
// /api/spaces/<space>/<category>/posts.
//
// Serial: both tests + the afterAll mutate categories on the shared `example`
// space. Under fullyParallel the two tests would otherwise land on different
// workers, and the file's afterAll (run per worker) could delete the
// `has-posts` category while the other worker's test was still using it.
test.describe.serial('Categories in Space Editor', () => {
  test('delete empty category with confirm modal', async ({ page }) => {
    await page.goto('/_kanri/admin/spaces/example')
    // Scope to the Categories SectionCard (now bg-admin-surface after the
    // dark-mode token sweep, not bg-white).
    const catSection = page.locator('div.bg-admin-surface', { has: page.getByRole('heading', { name: 'Categories' }) })
    await expect(catSection).toBeVisible()

    // Create an empty category to delete
    await catSection.getByRole('button', { name: 'New', exact: true }).click()
    const input = page.getByPlaceholder('Category name')
    await input.fill('Delete Me Empty')
    await page.getByRole('button', { name: 'Create' }).click()
    await expect(page.getByRole('button', { name: 'Delete Me Empty' })).toBeVisible({ timeout: 5000 })

    // Click delete icon
    const catRow = page.locator('.divide-y > div').filter({ hasText: 'Delete Me Empty' })
    await catRow.locator('[title="Delete category"]').click()

    // Simple confirm modal for empty category
    await expect(page.getByText('This category is empty')).toBeVisible()
    // Click the confirm "Delete" button inside the modal
    await page.getByRole('button', { name: 'Delete', exact: true }).click()

    // Category should be gone
    await expect(page.getByRole('button', { name: 'Delete Me Empty' })).not.toBeVisible({ timeout: 5000 })
  })

  test('delete category with posts shows picker modal', async ({ page }) => {
    // Clean up leftover artifacts from prior runs
    await deletePost('test-post-in-category', { category: 'general' })
    await deletePost('test-post-in-category', { category: 'has-posts' })
    await apiFetch('/spaces/example/categories/has-posts', {
      method: 'DELETE',
      body: JSON.stringify({}),
    }).catch(() => {})

    // Create a new category, then a post inside it, via the API.
    await apiFetch('/spaces/example/categories', {
      method: 'POST',
      body: JSON.stringify({ name: 'Has Posts' }),
    })
    await seedPost('test-post-in-category', 'Test Post In Category', { category: 'has-posts' })

    // Wait until the backend reports the post under has-posts, so the page's
    // category list shows post_count > 0 and the delete opens the picker modal
    // (not the empty-category confirm).
    await expect.poll(async () => {
      const res = await apiFetch('/spaces/example/categories')
      if (!res.ok) return -1
      const cats = await res.json() as Array<{ slug: string; post_count: number }>
      return cats.find(c => c.slug === 'has-posts')?.post_count ?? -1
    }, { timeout: 5_000 }).toBe(1)

    await page.goto('/_kanri/admin/spaces/example')
    await expect(page.getByRole('heading', { name: 'Categories' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Has Posts' })).toBeVisible({ timeout: 5000 })

    // Click delete icon for "Has Posts"
    const catRow = page.locator('.divide-y > div').filter({ hasText: 'Has Posts' })
    await catRow.locator('[title="Delete category"]').click()

    // Post picker modal should show; without a selection every post goes to General
    await expect(page.getByText('Test Post In Category')).toBeVisible()
    await expect(page.getByText('1 post will be moved to General.')).toBeVisible()

    // Click Move & delete
    await page.getByRole('button', { name: 'Move & delete' }).click()

    // The delete waits while the seeded post is still being published, so the
    // category can stay in the list for that long.
    await expect(page.getByRole('button', { name: 'Has Posts' })).not.toBeVisible(PUBLICATION_SHOWN)
  })

  test.afterAll(async () => {
    // Best-effort cleanup so re-runs and sibling specs start clean.
    await deletePost('test-post-in-category', { category: 'has-posts' })
    await apiFetch('/spaces/example/categories/has-posts', {
      method: 'DELETE',
      body: JSON.stringify({}),
    }).catch(() => {})
  })
})

// A delete whose first batch does not reach every post answers 202 and goes on
// in the background. A batch moves at most 500 posts, so 501 posts need two.
test.describe('Background category delete', { tag: '@heavy' }, () => {
  const count = 501
  const slugs = Array.from({ length: count }, (_, i) => `bulk-delete-${i + 1}`)

  async function postCount(category: string): Promise<number> {
    const res = await apiFetch('/spaces/example/categories')
    if (!res.ok) return -1
    const cats = await res.json() as Array<{ slug: string; post_count: number }>
    return cats.find(c => c.slug === category)?.post_count ?? -1
  }

  test('a large category delete runs in the background and lands in General', async ({ page }) => {
    test.setTimeout(600_000)
    await apiFetch('/spaces/example/categories', { method: 'POST', body: JSON.stringify({ name: 'Bulk Delete' }) })
    for (let i = 0; i < count; i += 20) {
      await Promise.all(slugs.slice(i, i + 20).map(slug => seedPost(slug, `Bulk ${slug}`, { category: 'bulk-delete' })))
    }
    await expect.poll(() => postCount('bulk-delete'), { timeout: 30_000 }).toBe(count)
    const general = await postCount('general')

    await page.goto('/_kanri/admin/spaces/example')
    const row = page.getByTestId('category-row-bulk-delete')
    await row.locator('[title="Delete category"]').click()
    await page.getByRole('button', { name: 'Move & delete' }).click()

    await expect(page.getByRole('button', { name: 'Move & delete' })).toBeHidden()
    await expect(row).toContainText('Deleting:')
    await expect(row.getByRole('button', { name: 'Stop' })).toBeVisible()
    await expect(page.getByTestId('category-deleted-notice'))
      .toHaveText('Deleted “Bulk Delete”. 501 posts moved to General.', { timeout: 60_000 })

    await page.reload()
    await expect(page.getByTestId('category-row-general')).toBeVisible()
    await expect(row).toHaveCount(0)
    await expect.poll(() => postCount('general')).toBe(general + count)
  })

  test.afterAll(async () => {
    for (let i = 0; i < count; i += 20) {
      await Promise.all(slugs.slice(i, i + 20).flatMap(slug => [
        deletePost(slug, { category: 'general' }),
        deletePost(slug, { category: 'bulk-delete' }),
      ]))
    }
    await apiFetch('/spaces/example/categories/bulk-delete', {
      method: 'DELETE',
      body: JSON.stringify({}),
    }).catch(() => {})
  })
})
