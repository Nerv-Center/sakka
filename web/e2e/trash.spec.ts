import { test, expect, type Page } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'

/**
 * Trash workflow tests. The first 3 mock API responses to avoid server rebuild
 * contention under parallel workers — the API logic is covered by Rust tests.
 * The editor test needs a real post for CodeMirror to load, so it uses the API
 * with retry + a mocked DELETE response.
 */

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

// --- Mock data matching real API types ---

function makePostEntry(slug: string) {
  return {
    space: 'example', category: 'general', slug,
    title: slug.replace(/-/g, ' '), summary: null, tags: [],
    date: '2026-01-01', draft: false, publish_at: null,
    visibility: 'public', sticky: false, parent: null, license: null,
    cover: null, modified: null,
  }
}

function makeTrashedPost(slug: string) {
  return {
    space: 'example', category: 'general', slug,
    title: slug.replace(/-/g, ' '), summary: null, tags: [],
    date: '2026-01-01', draft: false,
    deleted_at: new Date().toISOString(),
  }
}

// --- Route mocks ---

/** Mock /api/posts (the "all posts" endpoint used by ContentPage). */
async function mockAllPosts(page: Page, slugs: string[]) {
  await page.route('**/api/posts', route => {
    if (route.request().method() === 'GET') {
      return route.fulfill({
        status: 200, contentType: 'application/json',
        body: JSON.stringify(slugs.map(makePostEntry)),
      })
    }
    return route.fallback()
  })
}

/** Mock /api/trash (the trash list endpoint). */
async function mockTrashList(page: Page, slugs: string[]) {
  await page.route('**/api/trash', route => {
    if (route.request().method() === 'GET') {
      return route.fulfill({
        status: 200, contentType: 'application/json',
        body: JSON.stringify(slugs.map(makeTrashedPost)),
      })
    }
    return route.fallback()
  })
}

async function mockSoftDelete(page: Page, slug: string) {
  await page.route(`**/api/spaces/example/general/posts/${slug}`, route => {
    if (route.request().method() === 'DELETE') {
      return route.fulfill({ status: 200, contentType: 'application/json', body: '{"ok":true}' })
    }
    return route.fallback()
  })
}

async function mockRestore(page: Page, slug: string) {
  await page.route(`**/api/trash/example/general/${slug}`, route => {
    if (route.request().method() === 'POST') {
      return route.fulfill({ status: 200, contentType: 'application/json', body: '{"ok":true}' })
    }
    return route.fallback()
  })
}

async function mockPermanentDelete(page: Page, slug: string) {
  await page.route(`**/api/trash/example/general/${slug}`, route => {
    if (route.request().method() === 'DELETE') {
      return route.fulfill({ status: 200, contentType: 'application/json', body: '{"ok":true}' })
    }
    return route.fallback()
  })
}

// --- Real API helpers (editor test only) ---

async function createPostWithRetry(slug: string) {
  const title = slug.replace(/-/g, ' ')
  for (let attempt = 0; attempt < 3; attempt++) {
    const resp = await fetch(`${API}/spaces/example/general/posts`, {
      method: 'POST', headers: authHeaders(),
      body: JSON.stringify({ title, slug, body: '= test' }),
    })
    if (resp.ok || resp.status === 409) return
    if (attempt < 2) await new Promise(r => setTimeout(r, 1000 * (attempt + 1)))
    else throw new Error(`Create post '${slug}' failed after 3 attempts: ${resp.status}`)
  }
}

async function cleanup(slug: string) {
  await fetch(`${API}/trash/example/general/${slug}`, { method: 'DELETE', headers: authHeaders(false) }).catch(() => {})
  await fetch(`${API}/spaces/example/general/posts/${slug}`, { method: 'DELETE', headers: authHeaders(false) }).catch(() => {})
}

// --- Tests ---

test.describe('Trash', () => {
  test('deleting a post from content page moves it to trash', async ({ page }) => {
    const slug = `trash-content-${Date.now()}`
    const title = slug.replace(/-/g, ' ')

    await mockAllPosts(page, [slug])
    await mockSoftDelete(page, slug)

    await page.goto('/_kanri/posts')
    await expect(page.getByText(title)).toBeVisible({ timeout: 10_000 })

    const row = page.locator('tr', { hasText: title })
    await row.locator('button[title="Move to Trash"]').click()

    await expect(page.getByText(/to trash\? You can restore/)).toBeVisible()
    const trashResponse = page.waitForResponse(r => r.url().includes(`/posts/${slug}`) && r.request().method() === 'DELETE')
    await page.locator('.btn-danger').click()
    await trashResponse

    await expect(page.locator('tbody').getByText(title)).not.toBeVisible({ timeout: 10_000 })

    // Verify appears in trash
    await mockTrashList(page, [slug])
    await page.goto('/_kanri/trash')
    await expect(page.getByText(title)).toBeVisible({ timeout: 10_000 })
  })

  test('restore post from trash', async ({ page }) => {
    const slug = `trash-restore-${Date.now()}`
    const title = slug.replace(/-/g, ' ')

    await mockTrashList(page, [slug])
    await mockRestore(page, slug)

    await page.goto('/_kanri/trash')
    await expect(page.getByText(title)).toBeVisible({ timeout: 10_000 })

    const row = page.locator('tr', { hasText: title })
    const restoreResponse = page.waitForResponse(r => r.url().includes(slug) && r.request().method() === 'POST')
    await row.locator('button[title="Restore"]').click()
    await restoreResponse

    await expect(page.locator('tbody').getByText(title)).not.toBeVisible({ timeout: 10_000 })

    // Verify back in posts list
    await mockAllPosts(page, [slug])
    await page.goto('/_kanri/posts')
    await expect(page.getByText(title)).toBeVisible({ timeout: 10_000 })
  })

  test('permanently delete from trash', async ({ page }) => {
    const slug = `trash-perma-${Date.now()}`
    const title = slug.replace(/-/g, ' ')

    await mockTrashList(page, [slug])
    await mockPermanentDelete(page, slug)

    await page.goto('/_kanri/trash')
    await expect(page.getByText(title)).toBeVisible({ timeout: 10_000 })

    const row = page.locator('tr', { hasText: title })
    await row.locator('button[title="Delete permanently"]').click()

    await expect(page.getByText(/Permanently delete/)).toBeVisible()
    const deleteResponse = page.waitForResponse(r => r.url().includes(slug) && r.request().method() === 'DELETE')
    await page.locator('.btn-danger').click()
    await deleteResponse

    await expect(page.locator('tbody').getByText(title)).not.toBeVisible({ timeout: 5000 })
  })

  test('editor delete moves to trash and navigates to posts', async ({ page }) => {
    const slug = `trash-editor-${Date.now()}`
    await cleanup(slug)
    await createPostWithRetry(slug)

    // Mock the DELETE so rebuild contention can't 500
    await page.route(`**/api/spaces/example/general/posts/${slug}`, route => {
      if (route.request().method() === 'DELETE') {
        return route.fulfill({ status: 200, contentType: 'application/json', body: '{"ok":true}' })
      }
      return route.fallback()
    })

    try {
      await page.goto(`/_kanri/editor/example/general/${slug}`)
      await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

      page.once('dialog', d => d.accept())

      await page.getByTitle('More options').click()
      const menuItem = page.locator('button.dd-item', { hasText: 'Move to trash' })
      await expect(menuItem).toBeVisible()
      await menuItem.click()

      await expect(page).toHaveURL(/\/_kanri\/posts/, { timeout: 10_000 })
    } finally {
      await cleanup(slug)
    }
  })
})
