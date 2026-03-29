/**
 * Security regression tests — browser-only.
 *
 * Most security tests (path traversal, file upload rejection, slug
 * validation, security headers, CORS, secrets isolation) are covered by
 * Rust unit tests in engine/src/api/ and engine/crates/sakka-security/.
 *
 * This file contains ONLY the tests that require a real browser.
 */
import { test, expect } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'

const __dirname = dirname(fileURLToPath(import.meta.url))
const BASE = `http://localhost:${process.env.TEST_PORT || 4445}/api`

function adminToken(): string {
  const state = JSON.parse(readFileSync(join(__dirname, '.auth', 'state.json'), 'utf-8'))
  const entry = state.origins?.[0]?.localStorage?.find((e: { name: string }) => e.name === 'sakka_token')
  if (!entry) throw new Error('No sakka_token found in auth state')
  return entry.value as string
}

async function api(path: string, init: RequestInit = {}) {
  return fetch(`${BASE}${path}`, {
    ...init,
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${adminToken()}`, ...init.headers },
  })
}

test.describe('Preview sandbox', () => {
  test('preview iframe has sandbox attribute without allow-scripts', async ({ page }) => {
    await api('/spaces/example/general/posts', {
      method: 'POST',
      body: JSON.stringify({ title: 'Sandbox Test', body: '= Sandbox\n\nTest content.' }),
    })

    await page.goto('/_kanri/editor/example/general/sandbox-test')
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    await page.keyboard.press('Control+Shift+P')

    const iframe = page.locator('iframe[sandbox]')
    await expect(iframe).toBeVisible({ timeout: 5_000 })

    const sandbox = await iframe.getAttribute('sandbox')
    expect(sandbox).toBeTruthy()
    expect(sandbox).not.toContain('allow-scripts')

    await api('/spaces/example/general/posts/sandbox-test', { method: 'DELETE' })
    await fetch(`${BASE}/trash/example/general/sandbox-test`, {
      method: 'DELETE',
      headers: { Authorization: `Bearer ${adminToken()}` },
    })
  })
})
