import { test, expect, type Page, type Locator } from './fixtures'
import { pickSearchSelect } from './helpers'
import { apiFetch, seedPost, deletePost } from './_helpers'

// Unique category for this spec's move target. A timestamp suffix keeps it
// distinct from any category another spec creates in the shared test DB.
const TARGET_CAT = `move-target-${Date.now()}`

/**
 * Ensure the MoveModal's destination space is `label`.
 *
 * A single-post move pre-fills the post's current space asynchronously (the
 * modal awaits listSpaces() before applying the pre-selection), so the space
 * trigger briefly shows the "Select space..." placeholder before flipping to
 * the space name. Wait for the selected state to settle first; only if the
 * picker is still showing after that grace period (the bulk-move case, which
 * has no pre-fill) do we open it and pick — explicitly, since a concurrent
 * spec may have added a second writable space to the shared DB.
 */
async function ensureSpace(page: Page, modal: Locator, label = 'Example') {
  const selected = modal.locator('button', { hasText: label }).first()
  const picker = modal.getByRole('button', { name: 'Select space...' })
  // Settle: either the pre-fill applies (selected) or it stays a picker.
  await expect(selected.or(picker)).toBeVisible({ timeout: 5_000 })
  if (!(await selected.isVisible()) && (await picker.isVisible())) {
    await pickSearchSelect(page, 'Select space...', label)
  }
  await expect(selected).toBeVisible({ timeout: 5_000 })
}

test.describe('Move posts', () => {
  // Create the move-target category before move tests, clean up after.
  test.beforeAll(async () => {
    await apiFetch('/spaces/example/categories', {
      method: 'POST',
      body: JSON.stringify({ name: TARGET_CAT }),
    })
  })

  test.afterAll(async () => {
    await apiFetch(`/spaces/example/categories/${TARGET_CAT}`, {
      method: 'DELETE',
      body: JSON.stringify({}),
    }).catch(() => {})
  })

  test('move single post via content page', async ({ page }) => {
    const slug = `move-test-post-${Date.now()}`
    await seedPost(slug, 'Move Test Post')

    await page.goto('/_kanri/posts')
    await expect(page.getByText('Move Test Post')).toBeVisible({ timeout: 10_000 })

    // Open the post's actions, then choose Move.
    const row = page.locator('tr', { hasText: 'Move Test Post' })
    await row.getByRole('button', { name: 'Actions for Move Test Post' }).click()
    await page.getByRole('dialog', { name: 'Actions for Move Test Post' }).getByRole('button', { name: 'Move', exact: true }).click()

    // Move modal should appear
    const modal = page.getByRole('dialog')
    await expect(modal.getByText('Move "Move Test Post"')).toBeVisible()

    // Space is pre-filled to the post's current space (example) for a
    // single-post move — wait for that to settle, then pick the category.
    await expect(modal.locator('button', { hasText: 'Example' }).first()).toBeVisible({ timeout: 5_000 })
    const catTrigger = page.locator('button', { hasText: 'Select category...' }).first()
    await expect(catTrigger).toBeEnabled({ timeout: 5000 })
    await pickSearchSelect(page, 'Select category...', TARGET_CAT)

    // Click Move button in modal
    await modal.locator('button', { hasText: /^Move$/ }).click()

    // Post should now show the new location in the table
    const location = row.locator('.post-category')
    await expect(location).toHaveText(`example/${TARGET_CAT}`, { timeout: 5000 })
    await expect(location).toBeVisible()

    // Confirm the move persisted server-side (round-trip readback).
    const movedRes = await apiFetch(`/spaces/example/${TARGET_CAT}/posts/${slug}`)
    expect(movedRes.ok).toBe(true)

    // Clean up: move back and delete
    await apiFetch(`/spaces/example/${TARGET_CAT}/posts/${slug}/move`, {
      method: 'POST',
      body: JSON.stringify({ target_space: 'example', target_category: 'general' }),
    })
    await deletePost(slug)
  })

  test('bulk move posts via content page', async ({ page }) => {
    const stamp = Date.now()
    const slugA = `bulk-move-a-${stamp}`
    const slugB = `bulk-move-b-${stamp}`
    await seedPost(slugA, 'Bulk Move A')
    await seedPost(slugB, 'Bulk Move B')

    await page.goto('/_kanri/posts')
    await expect(page.getByText('Bulk Move A')).toBeVisible({ timeout: 10_000 })

    // Select both posts
    const rowA = page.locator('tr', { hasText: 'Bulk Move A' })
    const rowB = page.locator('tr', { hasText: 'Bulk Move B' })
    await rowA.locator('input[type="checkbox"]').check()
    await rowB.locator('input[type="checkbox"]').check()

    const actionBar = page.getByRole('group', { name: 'Selected posts' })
    await expect(actionBar).toBeVisible({ timeout: 5000 })
    await expect(actionBar).toContainText('2 selected')
    await actionBar.getByRole('button', { name: 'Move', exact: true }).click()

    // Move modal should show count
    const modal = page.getByRole('dialog')
    await expect(modal.getByText('Move 2 posts')).toBeVisible()

    // Bulk move has no pre-fill — pick the destination space explicitly.
    await ensureSpace(page, modal)
    const catTrigger = page.locator('button', { hasText: 'Select category...' }).first()
    await expect(catTrigger).toBeEnabled({ timeout: 5000 })
    await pickSearchSelect(page, 'Select category...', TARGET_CAT)

    await modal.locator('button', { hasText: /^Move$/ }).click()

    // Both should now show new location
    for (const row of [rowA, rowB]) {
      await expect(row.locator('.post-category')).toHaveText(`example/${TARGET_CAT}`, { timeout: 5000 })
      await expect(row.locator('.post-category')).toBeVisible()
    }

    // Confirm both moves persisted server-side.
    for (const slug of [slugA, slugB]) {
      const res = await apiFetch(`/spaces/example/${TARGET_CAT}/posts/${slug}`)
      expect(res.ok).toBe(true)
    }

    // Clean up
    for (const slug of [slugA, slugB]) {
      await apiFetch(`/spaces/example/${TARGET_CAT}/posts/${slug}/move`, {
        method: 'POST',
        body: JSON.stringify({ target_space: 'example', target_category: 'general' }),
      })
      await deletePost(slug)
    }
  })
})
