import { test, expect } from './fixtures'
import type { APIRequestContext } from './fixtures'

// POST /api/build with retry — identical to the pattern in card-patterns.spec.ts.
async function triggerBuild(request: APIRequestContext) {
  for (let attempt = 0; attempt < 5; attempt++) {
    const res = await request.post('/api/build')
    if (res.ok()) return
    if (attempt < 4) await new Promise(r => setTimeout(r, 2000 * (attempt + 1)))
    else {
      const body = await res.text()
      throw new Error(`Build failed after 5 attempts (${res.status()}): ${body}`)
    }
  }
}

test.describe('Card identity floor', { tag: '@heavy' }, () => {
  test.describe.configure({ mode: 'serial' })

  // RETARGETED to the universal CardSpec partial; selectors live-confirmed via MCP
  // but not yet run under Playwright (the fixture needs a release binary). The
  // `feature` card is gone — every space renders through one partial, and a
  // coverless space with card_source=og resolves to the og face
  // (`.card-body[data-face="og"]` → the generated identity image). `example` is a
  // public scaffold blog, so it appears in the home grid. Drop `.fixme` once a
  // @heavy release-build run is green.
  test('coverless space with source=og renders its identity card on the home grid', async ({ page, request }) => {
    // Force example onto its generated identity card: no cover, source=og.
    const putRes = await request.patch('/api/settings/space/example', {
      data: { cover: null, card_source: 'og' },
    })
    expect(putRes.ok()).toBe(true)

    // Rebuild so the static homepage + per-space identity PNG reflect the change.
    await triggerBuild(request)

    // The per-space identity PNG exists and serves (example is a blog → /blogs/example).
    const og = await request.get('/blogs/example/og-image.png')
    expect(og.ok()).toBe(true)
    expect(og.headers()['content-type']).toContain('image/png')

    // Home grid: example's card renders with the og face — its body is the identity
    // image (the always-present nameplate is hidden by CSS). Cache-bust the goto:
    // the homepage is served with max-age, so a plain reload can be stale post-build.
    await page.goto('/?_cb=' + Date.now())
    const card = page.locator('a.space-card[href*="/blogs/example/"]')
    await expect(card).toBeVisible({ timeout: 10_000 })
    await expect(card.locator('.card-body')).toHaveAttribute('data-face', 'og')
    await expect(card.locator('img.card-media')).toHaveAttribute('src', /og-image\.png$/)

    // The space's own social meta points at its identity image.
    await page.goto('/blogs/example/?_cb=' + Date.now())
    const ogImage = await page.locator('meta[property="og:image"]').getAttribute('content')
    expect(ogImage).toContain('/blogs/example/og-image.png')
    const twImage = await page.locator('meta[name="twitter:image"]').getAttribute('content')
    expect(twImage).toContain('/blogs/example/og-image.png')

    // Cleanup.
    await request.patch('/api/settings/space/example', { data: { cover: null, card_source: null } })
  })
})
