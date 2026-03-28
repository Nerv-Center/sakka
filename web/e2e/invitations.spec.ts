import { test, expect } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'

const __filename = fileURLToPath(import.meta.url)
const __dirname = dirname(__filename)

const BASE = `http://localhost:${process.env.TEST_PORT || 4445}`
const API = `${BASE}/api`

/** Read the admin token from the Playwright auth state file. */
function adminToken(): string {
  const state = JSON.parse(
    readFileSync(join(__dirname, '.auth', 'state.json'), 'utf-8'),
  )
  const origin = state.origins?.find((o: { origin: string }) => o.origin.includes('localhost'))
  const entry = origin?.localStorage?.find((e: { name: string }) => e.name === 'sakka_token')
  if (!entry) throw new Error('No sakka_token found in auth state')
  return entry.value as string
}

/** Authenticated fetch wrapper for admin API calls. */
async function adminFetch(path: string, options: RequestInit = {}) {
  return fetch(`${API}${path}`, {
    ...options,
    headers: {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${adminToken()}`,
      ...options.headers,
    },
  })
}

// ── Invitations settings page (authenticated) ────────────────────────

test.describe('Invitations settings', () => {
  test('shows invitations page', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/settings/invitations')
    await expect(page.getByRole('heading', { name: 'Invitations' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Create invitation' })).toBeVisible()
  })

  test('create invitation shows link', async ({ page }) => {
    await page.goto('/_kanri/settings/invitations')
    await expect(page.getByRole('button', { name: 'Create invitation' })).toBeVisible()

    await page.getByPlaceholder('user@example.com').fill('test@example.com')
    await page.locator('select').selectOption('editor')

    await page.getByRole('button', { name: 'Create invitation' }).click()

    await expect(page.getByText('Invitation created')).toBeVisible({ timeout: 5_000 })
    await expect(page.locator('code')).toContainText('register?token=')

    // Verify invitation was persisted to the backend
    const listRes = await page.request.get(`${API}/admin/invitations`)
    const invitations = await listRes.json()
    expect(invitations.length).toBeGreaterThan(0)
  })

  test('created invitation appears in list', async ({ page }) => {
    const email = `list-${Date.now()}@example.com`
    await page.goto('/_kanri/settings/invitations')
    await expect(page.getByRole('button', { name: 'Create invitation' })).toBeVisible()

    await page.getByPlaceholder('user@example.com').fill(email)
    await page.locator('select').selectOption('author')
    await page.getByRole('button', { name: 'Create invitation' }).click()
    await expect(page.getByText('Invitation created')).toBeVisible({ timeout: 5_000 })

    await expect(page.getByText(email)).toBeVisible()
    await expect(page.locator('li').filter({ hasText: email }).getByText('pending')).toBeVisible()
  })

  test('revoke invitation removes it from backend', async ({ request }) => {
    const email = `revoke-${Date.now()}@example.com`

    // Create invitation
    const createRes = await request.post(`${API}/admin/invitations`, {
      data: { email, role: 'author' },
    })
    expect(createRes.ok()).toBeTruthy()
    const { token_hash } = await createRes.json() as { token_hash: string }

    // Verify it exists in list
    const listBefore = await request.get(`${API}/admin/invitations`)
    const before = await listBefore.json() as Array<{ email?: string; token_hash: string }>
    expect(before.find(i => i.token_hash === token_hash)).toBeTruthy()

    // Revoke via API
    const revokeRes = await request.delete(`${API}/admin/invitations/${encodeURIComponent(token_hash)}`)
    expect(revokeRes.status()).toBe(204)

    // Verify it's gone from list
    const listAfter = await request.get(`${API}/admin/invitations`)
    const after = await listAfter.json() as Array<{ token_hash: string }>
    expect(after.find(i => i.token_hash === token_hash)).toBeUndefined()
  })
})

// ── Registration (unauthenticated) ────────────────────────────────────

test.describe('Registration', () => {
  test.use({ storageState: { cookies: [], origins: [] } })

  test('register with valid invitation token', async ({}) => {
    const email = `register-${Date.now()}@example.com`
    const testUser = `e2e_invited_${Date.now()}`

    // Create invitation via admin API
    const createRes = await adminFetch('/admin/invitations', {
      method: 'POST',
      body: JSON.stringify({ email, role: 'author' }),
    })
    expect(createRes.ok).toBeTruthy()
    const { token } = await createRes.json() as { token: string }

    // Register via API with the invitation token
    const registerRes = await fetch(`${API}/auth/register`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        username: testUser,
        password: 'test_password_456',
        invitation_token: token,
      }),
    })
    expect(registerRes.ok).toBeTruthy()
    const authData = await registerRes.json() as { token: string; user: { username: string; role: string } }
    expect(authData.user.username).toBe(testUser)
    expect(authData.user.role).toBe('author')

    // Verify the invitation is now marked as used
    const listRes = await adminFetch('/admin/invitations')
    expect(listRes.ok).toBeTruthy()
    const invitations = await listRes.json() as Array<{
      email?: string
      used_at?: number | null
    }>
    const used = invitations.find(i => i.email === email)
    expect(used).toBeDefined()
    expect(used!.used_at).not.toBeNull()
  })

  test('register without token is rejected', { tag: '@smoke' }, async ({ page }) => {
    await page.goto('/_kanri/register')

    await expect(page.getByText('Invitation required')).toBeVisible()
    await expect(page.getByLabel('Username')).not.toBeVisible()
  })
})
