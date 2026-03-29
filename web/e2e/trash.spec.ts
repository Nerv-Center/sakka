import { test, expect } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'

const __filename = fileURLToPath(import.meta.url)
const __dirname = dirname(__filename)

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

function adminToken(): string {
  const state = JSON.parse(
    readFileSync(join(__dirname, '.auth', 'state.json'), 'utf-8'),
  )
  const origin = state.origins?.find((o: { origin: string }) => o.origin.includes('localhost'))
  const entry = origin?.localStorage?.find((e: { name: string }) => e.name === 'sakka_token')
  if (!entry) throw new Error('No sakka_token found in auth state')
  return entry.value as string
}

async function api(path: string, options: RequestInit = {}) {
  const res = await fetch(`${API}${path}`, {
    ...options,
    headers: {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${adminToken()}`,
      ...options.headers,
    },
  })
  return res.json()
}

async function authFetch(url: string, options: RequestInit = {}) {
  return fetch(url, {
    ...options,
    headers: {
      Authorization: `Bearer ${adminToken()}`,
      ...options.headers,
    },
  })
}

test.describe('Trash', () => {
  test('trash page shows in sidebar', async ({ page }) => {
    await page.goto('/_kanri/posts')
    const sidebar = page.locator('aside')
    await expect(sidebar.getByText('Trash')).toBeVisible()
  })

  test('trash page shows empty state when no trashed posts', async ({ page }) => {
    // Ensure trash is empty by clearing any leftover items
    const trashRes = await api('/trash')
    if (Array.isArray(trashRes)) {
      for (const item of trashRes) {
        await authFetch(`${API}/trash/${item.space}/${item.category}/${item.slug}`, { method: 'DELETE' })
      }
    }

    await page.goto('/_kanri/trash')
    await expect(page.getByText('Trash is empty.')).toBeVisible({ timeout: 5000 })
    await expect(page.getByText('0 items')).toBeVisible()
  })

  test('trash page shows table with correct headers and count', async ({ page }) => {
    // Create and trash a post so the table is populated
    await api('/spaces/example/general/posts', {
      method: 'POST',
      body: JSON.stringify({ title: 'Table Test Post', body: '= Table Test' }),
    })
    await authFetch(`${API}/spaces/example/general/posts/table-test-post`, { method: 'DELETE' })

    await page.goto('/_kanri/trash')
    await expect(page.getByText('Table Test Post')).toBeVisible({ timeout: 10_000 })

    // Header should show item count
    await expect(page.getByText('1 item', { exact: false })).toBeVisible()

    // Table headers
    const thead = page.locator('thead')
    await expect(thead.getByText('Title')).toBeVisible()
    await expect(thead.getByText('Original location')).toBeVisible()
    await expect(thead.getByText('Deleted')).toBeVisible()

    // Row should show location and a relative time
    const row = page.locator('tr', { hasText: 'Table Test Post' })
    await expect(row.getByText('example/general')).toBeVisible()
    // deleted_at should render as a relative time (e.g. "Just now")
    await expect(row.getByText('Just now')).toBeVisible()

    // Clean up
    await authFetch(`${API}/trash/example/general/table-test-post`, { method: 'DELETE' })
  })

  test('deleting a post moves it to trash', async ({ page }) => {
    // Create a test post
    await api('/spaces/example/general/posts', {
      method: 'POST',
      body: JSON.stringify({ title: 'Trash Test Post', body: '= Trash Test\n\nContent.' }),
    })

    await page.goto('/_kanri/posts')
    await expect(page.getByText('Trash Test Post')).toBeVisible({ timeout: 10_000 })

    // Click trash icon on the test post row
    const row = page.locator('tr', { hasText: 'Trash Test Post' })
    await row.locator('button[title="Move to Trash"]').click()

    // Confirmation modal should appear with soft-delete wording
    const modal = page.locator('.fixed')
    await expect(modal.getByText("Move 'Trash Test Post' to trash?")).toBeVisible()
    await modal.locator('button', { hasText: 'Move to Trash' }).click()

    // Post should disappear from content list
    await expect(page.locator('tbody').getByText('Trash Test Post')).not.toBeVisible({ timeout: 5000 })

    // Navigate to trash page — post should be there
    await page.goto('/_kanri/trash')
    await expect(page.getByText('Trash Test Post')).toBeVisible({ timeout: 10_000 })
    const trashRow = page.locator('tr', { hasText: 'Trash Test Post' })
    await expect(trashRow.getByText('example/general')).toBeVisible()

    // Clean up: permanently delete from trash
    await authFetch(`${API}/trash/example/general/trash-test-post`, { method: 'DELETE' })
  })

  test('restore post from trash', async ({ page }) => {
    // Setup: create and trash a post
    await api('/spaces/example/general/posts', {
      method: 'POST',
      body: JSON.stringify({ title: 'Restore Test Post', body: '= Restore Test\n\nContent.' }),
    })
    await authFetch(`${API}/spaces/example/general/posts/restore-test-post`, { method: 'DELETE' })

    await page.goto('/_kanri/trash')
    await expect(page.getByText('Restore Test Post')).toBeVisible({ timeout: 10_000 })

    // Click restore button
    const row = page.locator('tr', { hasText: 'Restore Test Post' })
    await row.locator('button[title="Restore"]').click()

    // Post should disappear from trash
    await expect(page.getByText('Restore Test Post')).not.toBeVisible({ timeout: 5000 })

    // Should be back in posts list
    await page.goto('/_kanri/posts')
    await expect(page.getByText('Restore Test Post')).toBeVisible({ timeout: 10_000 })

    // Clean up: delete and permanently remove
    await authFetch(`${API}/spaces/example/general/posts/restore-test-post`, { method: 'DELETE' })
    await authFetch(`${API}/trash/example/general/restore-test-post`, { method: 'DELETE' })
  })

  test('permanently delete from trash', async ({ page }) => {
    // Setup: create and trash a post
    await api('/spaces/example/general/posts', {
      method: 'POST',
      body: JSON.stringify({ title: 'Perma Delete Post', body: '= Delete\n\nContent.' }),
    })
    await authFetch(`${API}/spaces/example/general/posts/perma-delete-post`, { method: 'DELETE' })

    await page.goto('/_kanri/trash')
    await expect(page.getByText('Perma Delete Post')).toBeVisible({ timeout: 10_000 })

    // Click permanent delete
    const row = page.locator('tr', { hasText: 'Perma Delete Post' })
    await row.locator('button[title="Delete permanently"]').click()

    // Confirmation should say "permanently"
    const modal = page.locator('.fixed')
    await expect(modal.getByText("Permanently delete 'Perma Delete Post'?")).toBeVisible()
    await modal.locator('button', { hasText: 'Delete permanently' }).click()

    // Should disappear from trash
    await expect(page.locator('tbody').getByText('Perma Delete Post')).not.toBeVisible({ timeout: 5000 })

    // Verify the post is truly gone via API — trash list must not include it
    const trashItems = await api('/trash')
    const stillInTrash = Array.isArray(trashItems) &&
      trashItems.some((item: any) => item.slug === 'perma-delete-post')
    expect(stillInTrash).toBe(false)
  })

  test('editor delete moves to trash and navigates to posts', async ({ page }) => {
    // Create a test post
    await api('/spaces/example/general/posts', {
      method: 'POST',
      body: JSON.stringify({ title: 'Editor Trash Test', body: '= Editor Trash\n\nContent.' }),
    })

    await page.goto('/_kanri/editor/example/general/editor-trash-test')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Click Delete and accept the dialog
    page.once('dialog', dialog => dialog.accept())
    await page.getByRole('button', { name: 'Delete' }).click()

    // Should navigate to posts
    await expect(page).toHaveURL(/\/_kanri\/posts/, { timeout: 5000 })

    // Post should be in trash
    await page.goto('/_kanri/trash')
    await expect(page.getByText('Editor Trash Test')).toBeVisible({ timeout: 10_000 })

    // Clean up
    await authFetch(`${API}/trash/example/general/editor-trash-test`, { method: 'DELETE' })
  })
})
