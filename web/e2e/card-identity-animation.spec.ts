import { test, expect } from './fixtures'
import type { APIRequestContext } from './fixtures'

// POST /api/build with retry — same pattern as the sibling card-identity specs.
async function triggerBuild(request: APIRequestContext) {
  for (let i = 0; i < 5; i++) {
    const r = await request.post('/api/build')
    if (r.ok()) return
    if (i < 4) await new Promise(s => setTimeout(s, 2000 * (i + 1)))
    else throw new Error(`Build failed (${r.status()}): ${await r.text()}`)
  }
}

test.describe('Card identity — animation source', { tag: '@heavy' }, () => {
  test.describe.configure({ mode: 'serial' })

  // RETARGETED to the universal CardSpec partial; selectors live-confirmed via MCP
  // but not yet run under Playwright (the fixture needs a release binary). The
  // animation face renders `.card-body[data-face="animation"]` → a
  // `.card-media.feature-anim.fx-<id>` element. `example` is a public scaffold space,
  // so it appears in the home grid. The write-boundary contract (persist + reject an
  // unknown id) is unchanged. Drop `.fixme` once a @heavy release-build run is green.
  test('animation source renders the chosen fx; unknown ids are rejected', async ({ page, request }) => {
    // 1. source=animation + a known curated id.
    const put = await request.patch('/api/settings/space/example', {
      data: { card_source: 'animation', card_animation: 'aurora' },
    })
    expect(put.ok()).toBe(true)
    await triggerBuild(request)

    const space = await (await request.get('/api/spaces/example')).json()
    expect(space.card_source).toBe('animation')
    expect(space.card_animation).toBe('aurora')

    // 2. example's home-grid card renders the animation face — the chosen fx, not a
    //    cover/identity image. Cache-bust: the homepage is served with max-age.
    await page.goto('/?_cb=' + Date.now())
    const card = page.locator('a.space-card[href*="/blogs/example/"]')
    await expect(card).toBeVisible({ timeout: 10_000 })
    await expect(card.locator('.card-body')).toHaveAttribute('data-face', 'animation')
    await expect(card.locator('.card-media.feature-anim.fx-aurora')).toHaveCount(1)
    await expect(card.locator('img.card-media')).toHaveCount(0) // animation face is a div, no image

    // 3. The catalog is authoritative at the write boundary: an unknown animation id
    //    is rejected (400), not silently stored.
    const bad = await request.patch('/api/settings/space/example', { data: { card_animation: 'doesnotexist' } })
    expect(bad.status()).toBe(400)
    // ...and the stored value is unchanged.
    const after = await (await request.get('/api/spaces/example')).json()
    expect(after.card_animation).toBe('aurora')

    // 4. Cleanup.
    await request.patch('/api/settings/space/example', { data: { card_source: null, card_animation: null } })
  })
})
