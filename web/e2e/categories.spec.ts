import { test, expect } from '@playwright/test'
import { apiFetch, seedPost, deletePost } from './_helpers'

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

    // Post picker modal should show
    await expect(page.getByText('1 post will be redistributed')).toBeVisible()
    await expect(page.getByText('Test Post In Category')).toBeVisible()

    // Without selecting anything, all posts go to General
    await expect(page.getByText(/will be moved to General/)).toBeVisible()

    // Click Move & Delete
    await page.getByRole('button', { name: 'Move & Delete' }).click()

    // Wait for modal to close, then category should be gone from the list
    await expect(page.getByRole('button', { name: 'Has Posts' })).not.toBeVisible({ timeout: 5000 })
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
