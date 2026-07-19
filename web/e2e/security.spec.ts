/**
 * Security regression tests — browser-only.
 *
 * Most security tests (path traversal, file upload rejection, slug
 * validation, security headers, CORS, secrets isolation) are covered by
 * Rust unit tests in engine/src/api/ and engine/crates/sakka-security/.
 *
 * The preview sandbox iframe test was removed because PreviewPane now
 * uses Shadow DOM (no iframe). HTML sanitization (ammonia) is tested
 * in Rust fuzz targets and unit tests.
 */
import { test, expect } from './fixtures'

test.describe('Security', () => {
  test('admin pages require authentication', async ({ browser }) => {
    // Use a fresh context with no auth state
    const context = await browser.newContext({ storageState: { cookies: [], origins: [] } })
    // Hand-built page — bypasses fixtures.ts's page override, so this spec
    // is not covered by the contract-console guard.
    const page = await context.newPage()

    await page.goto('/_kanri/dashboard')
    await expect(page).toHaveURL(/\/login/, { timeout: 5_000 })

    await context.close()
  })
})
