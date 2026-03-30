import { test, expect } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'

const __dirname = dirname(fileURLToPath(import.meta.url))
const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

function adminToken(): string {
  const state = JSON.parse(readFileSync(join(__dirname, '.auth', 'state.json'), 'utf-8'))
  const entry = state.origins?.[0]?.localStorage?.find((e: { name: string }) => e.name === 'sakka_token')
  if (!entry) throw new Error('No sakka_token found in auth state')
  return entry.value as string
}

function authHeaders(json = true): Record<string, string> {
  return { ...(json ? { 'Content-Type': 'application/json' } : {}), Authorization: `Bearer ${adminToken()}` }
}

async function createAndTrash(slug: string) {
  // Clean leftovers
  await fetch(`${API}/trash/example/general/${slug}`, { method: 'DELETE', headers: authHeaders(false) }).catch(() => {})
  await fetch(`${API}/spaces/example/general/posts/${slug}`, { method: 'DELETE', headers: authHeaders(false) }).catch(() => {})
  // Create
  await fetch(`${API}/spaces/example/general/posts`, {
    method: 'POST', headers: authHeaders(),
    body: JSON.stringify({ title: slug.replace(/-/g, ' '), slug, body: '= test' }),
  })
  // Soft-delete (trash)
  await fetch(`${API}/spaces/example/general/posts/${slug}`, { method: 'DELETE', headers: authHeaders(false) })
}

async function cleanup(slug: string) {
  await fetch(`${API}/trash/example/general/${slug}`, { method: 'DELETE', headers: authHeaders(false) }).catch(() => {})
  await fetch(`${API}/spaces/example/general/posts/${slug}`, { method: 'DELETE', headers: authHeaders(false) }).catch(() => {})
}

test.describe('Trash', () => {
  test('deleting a post from content page moves it to trash', async ({ page }) => {
    const slug = `trash-content-${Date.now()}`
    await fetch(`${API}/spaces/example/general/posts`, {
      method: 'POST', headers: authHeaders(),
      body: JSON.stringify({ title: 'Trash Content Test', slug, body: '= test' }),
    })

    try {
      await page.goto('/_kanri/posts')
      await expect(page.getByText('Trash Content Test')).toBeVisible({ timeout: 10_000 })

      const row = page.locator('tr', { hasText: 'Trash Content Test' })
      await row.locator('button[title="Move to Trash"]').click()

      const modal = page.locator('.fixed')
      await expect(modal.getByText(/Move.*to trash/)).toBeVisible()
      await modal.locator('button', { hasText: 'Move to Trash' }).click()

      await expect(page.locator('tbody').getByText('Trash Content Test')).not.toBeVisible({ timeout: 5000 })

      // Verify in trash
      await page.goto('/_kanri/trash')
      await expect(page.getByText('Trash Content Test')).toBeVisible({ timeout: 10_000 })
    } finally {
      await cleanup(slug)
    }
  })

  test('restore post from trash', async ({ page }) => {
    const slug = `trash-restore-${Date.now()}`
    await createAndTrash(slug)
    const title = slug.replace(/-/g, ' ')

    try {
      await page.goto('/_kanri/trash')
      await expect(page.getByText(title)).toBeVisible({ timeout: 10_000 })

      const row = page.locator('tr', { hasText: title })
      await row.locator('button[title="Restore"]').click()

      await expect(page.getByText(title)).not.toBeVisible({ timeout: 5000 })

      // Should be back in posts
      await page.goto('/_kanri/posts')
      await expect(page.getByText(title)).toBeVisible({ timeout: 10_000 })
    } finally {
      await cleanup(slug)
    }
  })

  test('permanently delete from trash', async ({ page }) => {
    const slug = `trash-perma-${Date.now()}`
    await createAndTrash(slug)
    const title = slug.replace(/-/g, ' ')

    await page.goto('/_kanri/trash')
    await expect(page.getByText(title)).toBeVisible({ timeout: 10_000 })

    const row = page.locator('tr', { hasText: title })
    await row.locator('button[title="Delete permanently"]').click()

    const modal = page.locator('.fixed')
    await expect(modal.getByText(/Permanently delete/)).toBeVisible()
    await modal.locator('button', { hasText: 'Delete permanently' }).click()

    await expect(page.locator('tbody').getByText(title)).not.toBeVisible({ timeout: 5000 })
  })

  test('editor delete moves to trash and navigates to posts', async ({ page }) => {
    const slug = `trash-editor-${Date.now()}`
    await fetch(`${API}/spaces/example/general/posts`, {
      method: 'POST', headers: authHeaders(),
      body: JSON.stringify({ title: 'Editor Trash Test', slug, body: '= test' }),
    })

    try {
      await page.goto(`/_kanri/editor/example/general/${slug}`)
      await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

      // Open overflow menu → Move to trash (uses native confirm dialog)
      await page.getByTitle('More options').click()
      page.once('dialog', d => d.accept())
      await page.getByText('Move to trash').click()

      // Should navigate to posts
      await expect(page).toHaveURL(/\/_kanri\/posts/, { timeout: 10_000 })
    } finally {
      await cleanup(slug)
    }
  })
})
