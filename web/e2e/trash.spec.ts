import { test, expect } from './fixtures'
import { apiFetch, seedPost, deletePost } from './_helpers'

/**
 * Trash workflow tests — real API-backed round-trips. Each test seeds a post
 * with a unique slug, drives the soft-delete / restore / permanent-delete UI,
 * then reads the result back through the API so we assert actual persistence,
 * not just a row vanishing. Unique slugs + containment assertions keep the
 * tests isolation-safe under the 2-worker shared server.
 */

/** Soft-delete a post (moves it to trash) without purging the trashed copy. */
async function moveToTrash(slug: string) {
  const res = await apiFetch(`/spaces/example/general/posts/${slug}`, { method: 'DELETE' })
  if (!res.ok) throw new Error(`soft-delete ${slug} failed: ${res.status}`)
}

/** True if the post is currently listed in the trash. */
async function inTrash(slug: string): Promise<boolean> {
  const res = await apiFetch('/trash')
  const items = (await res.json()) as Array<{ slug: string }>
  return items.some(p => p.slug === slug)
}

/** True if the (live) post exists at example/general. */
async function postExists(slug: string): Promise<boolean> {
  const res = await apiFetch(`/spaces/example/general/posts/${slug}`)
  return res.ok
}

test.describe('Trash', () => {
  test('deleting a post from posts page moves it to trash', async ({ page }) => {
    const slug = `trash-content-${Date.now()}`
    const title = slug.replace(/-/g, ' ')
    await seedPost(slug, title)

    try {
      await page.goto('/_kanri/posts')
      const row = page.locator('tr', { hasText: title })
      await expect(row).toBeVisible({ timeout: 10_000 })

      await row.getByRole('button', { name: `Actions for ${title}` }).click()
      await page.getByRole('dialog', { name: `Actions for ${title}` }).getByRole('button', { name: 'Move to Trash', exact: true }).click()
      await expect(page.getByText(/to trash\? You can restore/)).toBeVisible()

      const trashResponse = page.waitForResponse(
        r => r.url().includes(`/posts/${slug}`) && r.request().method() === 'DELETE',
      )
      await page.locator('.btn-danger').click()
      await trashResponse

      // Gone from the posts table…
      await expect(page.locator('tbody').getByText(title, { exact: true })).not.toBeVisible({ timeout: 10_000 })
      // …and present in trash (UI + API).
      await page.goto('/_kanri/trash')
      await expect(page.locator('tr', { hasText: title })).toBeVisible({ timeout: 10_000 })
      expect(await inTrash(slug)).toBe(true)
    } finally {
      await deletePost(slug)
    }
  })

  test('restore post from trash', async ({ page }) => {
    const slug = `trash-restore-${Date.now()}`
    const title = slug.replace(/-/g, ' ')
    await seedPost(slug, title)
    await moveToTrash(slug)

    try {
      await page.goto('/_kanri/trash')
      const row = page.locator('tr', { hasText: title })
      await expect(row).toBeVisible({ timeout: 10_000 })

      const restoreResponse = page.waitForResponse(
        r => r.url().includes(slug) && r.request().method() === 'POST',
      )
      await row.locator('button[title="Restore"]').click()
      await restoreResponse

      // Gone from trash…
      await expect(page.locator('tbody').getByText(title, { exact: true })).not.toBeVisible({ timeout: 10_000 })
      // …and the live post is back (API round-trip).
      expect(await postExists(slug)).toBe(true)
      expect(await inTrash(slug)).toBe(false)
    } finally {
      await deletePost(slug)
    }
  })

  test('permanently delete from trash', async ({ page }) => {
    const slug = `trash-perma-${Date.now()}`
    const title = slug.replace(/-/g, ' ')
    await seedPost(slug, title)
    await moveToTrash(slug)

    await page.goto('/_kanri/trash')
    const row = page.locator('tr', { hasText: title })
    await expect(row).toBeVisible({ timeout: 10_000 })

    await row.locator('button[title="Delete permanently"]').click()
    await expect(page.getByText(/Permanently delete/)).toBeVisible()

    const deleteResponse = page.waitForResponse(
      r => r.url().includes(slug) && r.request().method() === 'DELETE',
    )
    await page.locator('.btn-danger').click()
    await deleteResponse

    // Gone from trash for good (UI + API).
    await expect(page.locator('tbody').getByText(title, { exact: true })).not.toBeVisible({ timeout: 10_000 })
    expect(await inTrash(slug)).toBe(false)
  })

  test('editor delete moves to trash and navigates to posts', async ({ page }) => {
    const slug = `trash-editor-${Date.now()}`
    const title = slug.replace(/-/g, ' ')
    await seedPost(slug, title)

    try {
      await page.goto(`/_kanri/write/example/general/${slug}`)
      await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

      // Blog editor deletes via the head ⋯ menu. The delete is gated by TWO
      // native confirms (the editor page and the save composable each prompt),
      // so accept every dialog — `page.once` would leave the second one to be
      // auto-dismissed and silently cancel the delete.
      page.on('dialog', d => d.accept())
      await page.getByTestId('head-menu-trigger').click()
      const deleteItem = page.getByTestId('head-menu-delete')
      await expect(deleteItem).toBeVisible()

      const trashResponse = page.waitForResponse(
        r => r.url().includes(`/posts/${slug}`) && r.request().method() === 'DELETE',
      )
      await deleteItem.click()
      await trashResponse

      // handleDelete() routes to /posts → 301 → /admin/posts.
      await expect(page).toHaveURL(/\/_kanri\/admin\/posts/, { timeout: 10_000 })

      // The post landed in trash (API round-trip).
      expect(await inTrash(slug)).toBe(true)
    } finally {
      await deletePost(slug)
    }
  })
})
