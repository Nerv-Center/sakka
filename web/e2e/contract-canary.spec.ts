// Proves the fixtures' contract-console assertion actually fires: a page
// emitting a synthetic violation line must FAIL its spec; test.fail() turns
// that expected failure into a green result — and turns a silently broken
// listener (spec "passes") into a suite failure.
import { test } from './fixtures'

test('contract-console assertion trips on a violation (expected-fail canary)', async ({ page }) => {
  test.fail()
  await page.goto('/_kanri/')
  // Two-argument shape matching the real reportMismatch() call in
  // validate.ts (tagged string + capped errors array), not just the
  // single-argument case the predicate's unit test asserts in isolation.
  await page.evaluate(() =>
    console.error('[api] /canary response failed validation — backend shape drift?', [{ type: 45, path: '/name' }]),
  )
})
