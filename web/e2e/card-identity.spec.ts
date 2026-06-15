import { test, expect } from './fixtures'

// POST /api/build with retry — identical to the pattern in card-patterns.spec.ts.
async function triggerBuild(request: any) {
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

  // FIXME (superseded): the per-space "feature" card style is gone — the home grid is
  // container-uniform now, rendered through the universal CardSpec partial. A coverless
  // space resolves to the theme-nameplate (`.card-body[data-face="none"]`); the og:card
  // is opt-in via card_source. The per-space og:image/twitter:image meta (still emitted)
  // and the og-image.png route are covered by render unit tests. The og-face wiring
  // has landed (the partial emits `.card-body[data-face]`); to retarget, the spec must
  // first publish+list a space — the home grid hides unlisted — then assert that face.
  test.fixme('coverless feature card renders the self-contained og:card, which serves', async ({ page, request }) => {
    // The scaffold "example" space ships coverless → the feature card must fall
    // back to the generated per-space og:card. This is the B1 keystone and needs
    // no media fixture. Force cover empty so the coverless branch is exercised.
    const putRes = await request.put('/api/spaces/example/settings', {
      data: { cover: '' },
    })
    expect(putRes.ok()).toBe(true)

    // Rebuild so the static homepage + per-space identity PNG reflect the change.
    await triggerBuild(request)

    // The per-space identity PNG exists and serves (Task 1's output, at base_path).
    // example is a blog → base_path = /blogs/example.
    const og = await request.get('/blogs/example/og-image.png')
    expect(og.ok()).toBe(true)
    expect(og.headers()['content-type']).toContain('image/png')

    // Homepage grid renders the feature card pointing at that identity image,
    // with NO separate card title (the name-doubling rule: the image is the
    // complete, self-contained card — name+tagline+accent are baked into the PNG).
    await page.goto('/')
    const card = page.locator('.space-card--feature').first()
    await expect(card).toBeVisible({ timeout: 10_000 })
    await expect(card.locator('.feature-identity')).toHaveAttribute('src', '/blogs/example/og-image.png')
    await expect(card.locator('.feature-name')).toHaveCount(0) // no doubled title

    // The space's own social meta now points at its identity image. Read via the
    // DOM so the assertion sees the decoded attribute: Tera HTML-escapes the URL's
    // slashes to &#x2F; in the raw markup, which browsers decode transparently.
    await page.goto('/blogs/example/')
    const ogImage = await page.locator('meta[property="og:image"]').getAttribute('content')
    expect(ogImage).toContain('/blogs/example/og-image.png')
    const twImage = await page.locator('meta[name="twitter:image"]').getAttribute('content')
    expect(twImage).toContain('/blogs/example/og-image.png')

    // Cleanup: clear the cover.
    await request.put('/api/spaces/example/settings', { data: { cover: '' } })
  })
})
