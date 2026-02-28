import { test, expect } from '@playwright/test'
import { pickSearchSelect } from './helpers'

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

async function api(path: string, options: RequestInit = {}) {
  const res = await fetch(`${API}${path}`, {
    ...options,
    headers: { 'Content-Type': 'application/json', ...options.headers },
  })
  return res.json()
}

test.describe('Move posts', () => {
  // Create a test category before move tests, clean up after
  test.beforeAll(async () => {
    await api('/spaces/example/categories', {
      method: 'POST',
      body: JSON.stringify({ name: 'move-target' }),
    })
  })

  test.afterAll(async () => {
    await api('/spaces/example/categories/move-target', {
      method: 'DELETE',
      body: JSON.stringify({}),
    })
  })

  test('move single post via content page', async ({ page }) => {
    // Create a test post
    await api('/spaces/example/general/posts', {
      method: 'POST',
      body: JSON.stringify({ title: 'Move Test Post', body: '= Move Test\n\nContent.' }),
    })

    await page.goto('/_admin/posts')
    await expect(page.getByText('Move Test Post')).toBeVisible({ timeout: 10_000 })

    // Click the move icon for the test post row
    const row = page.locator('tr', { hasText: 'Move Test Post' })
    await row.locator('button[title="Move"]').click()

    // Move modal should appear
    const modal = page.locator('.fixed')
    await expect(modal.getByText('Move "Move Test Post"')).toBeVisible()

    // Space is pre-selected for single-post move; pick category
    const catTrigger = page.locator('button', { hasText: 'Select category...' }).first()
    await expect(catTrigger).toBeEnabled({ timeout: 5000 })
    await pickSearchSelect(page, 'Select category...', 'move-target')

    // Click Move button in modal
    await modal.locator('button', { hasText: /^Move$/ }).click()

    // Post should now show the new location
    await expect(row.getByText('example/move-target')).toBeVisible({ timeout: 5000 })

    // Clean up: move back and delete
    await api('/spaces/example/move-target/posts/move-test-post/move', {
      method: 'POST',
      body: JSON.stringify({ target_space: 'example', target_category: 'general' }),
    })
    await fetch(`${API}/spaces/example/general/posts/move-test-post`, { method: 'DELETE' })
    await fetch(`${API}/trash/example/general/move-test-post`, { method: 'DELETE' })
  })

  test('bulk move posts via content page', async ({ page }) => {
    // Create two test posts
    await api('/spaces/example/general/posts', {
      method: 'POST',
      body: JSON.stringify({ title: 'Bulk Move A', body: '= A' }),
    })
    await api('/spaces/example/general/posts', {
      method: 'POST',
      body: JSON.stringify({ title: 'Bulk Move B', body: '= B' }),
    })

    await page.goto('/_admin/posts')
    await expect(page.getByText('Bulk Move A')).toBeVisible({ timeout: 10_000 })

    // Select both posts
    const rowA = page.locator('tr', { hasText: 'Bulk Move A' })
    const rowB = page.locator('tr', { hasText: 'Bulk Move B' })
    await rowA.locator('input[type="checkbox"]').check()
    await rowB.locator('input[type="checkbox"]').check()

    // Click bulk Move in the action bar
    const actionBar = page.locator('.border-indigo-200')
    await expect(actionBar).toBeVisible({ timeout: 5000 })
    await actionBar.locator('button', { hasText: 'Move' }).first().click()

    // Move modal should show count
    const modal = page.locator('.fixed')
    await expect(modal.getByText('Move 2 posts')).toBeVisible()

    // Select destination (space not pre-selected for bulk move)
    await pickSearchSelect(page, 'Select space...', 'Example')
    const catTrigger = page.locator('button', { hasText: 'Select category...' }).first()
    await expect(catTrigger).toBeEnabled({ timeout: 5000 })
    await pickSearchSelect(page, 'Select category...', 'move-target')

    await modal.locator('button', { hasText: /^Move$/ }).click()

    // Both should now show new location
    await expect(rowA.getByText('example/move-target')).toBeVisible({ timeout: 5000 })
    await expect(rowB.getByText('example/move-target')).toBeVisible({ timeout: 5000 })

    // Clean up
    await api('/spaces/example/move-target/posts/bulk-move-a/move', {
      method: 'POST',
      body: JSON.stringify({ target_space: 'example', target_category: 'general' }),
    })
    await api('/spaces/example/move-target/posts/bulk-move-b/move', {
      method: 'POST',
      body: JSON.stringify({ target_space: 'example', target_category: 'general' }),
    })
    await fetch(`${API}/spaces/example/general/posts/bulk-move-a`, { method: 'DELETE' })
    await fetch(`${API}/spaces/example/general/posts/bulk-move-b`, { method: 'DELETE' })
    await fetch(`${API}/trash/example/general/bulk-move-a`, { method: 'DELETE' })
    await fetch(`${API}/trash/example/general/bulk-move-b`, { method: 'DELETE' })
  })
})
