import { test, expect } from './fixtures'
import type { APIRequestContext } from './fixtures'

// POST /api/build with retry — same pattern as card-identity.spec.ts.
async function triggerBuild(request: APIRequestContext) {
  for (let i = 0; i < 5; i++) {
    const r = await request.post('/api/build')
    if (r.ok()) return
    if (i < 4) await new Promise(s => setTimeout(s, 2000 * (i + 1)))
    else throw new Error(`Build failed (${r.status()}): ${await r.text()}`)
  }
}

test.describe('Card identity — source axis', { tag: '@heavy' }, () => {
  test.describe.configure({ mode: 'serial' })

  // The B2 keystone: an explicit card_source decouples the visual from "do I have a
  // cover". source=auto with a cover shows the cover face; source=og forces the
  // generated identity card instead — the override. The cover filename need not be a
  // real file: we assert which FACE the partial renders, not that the image loads.
  //
  // RETARGETED to the universal CardSpec partial (`.card-body[data-face]`); selectors
  // live-confirmed via MCP but not yet run under Playwright (the fixture needs a
  // release binary). `example` is a public scaffold space, so it appears in the home
  // grid. Drop `.fixme` once a @heavy release-build run is green.
  test('source=og overrides a cover; auto uses it', async ({ page, request }) => {
    const exampleCard = () => page.locator('a.space-card[href*="/blogs/example/"]')

    // 1. Cover + auto → example's card shows the cover face.
    await request.patch('/api/settings/space/example', {
      data: { cover: 'probe-cover.jpg', card_source: null },
    })
    await triggerBuild(request)
    // Cache-bust the goto: the homepage is served with max-age, stale post-build otherwise.
    await page.goto('/?_cb=' + Date.now())
    await expect(exampleCard()).toBeVisible({ timeout: 10_000 })
    await expect(exampleCard().locator('.card-body')).toHaveAttribute('data-face', 'cover')
    await expect(exampleCard().locator('img.card-media')).toHaveAttribute('src', /probe-cover\.jpg$/)

    // 2. source=og — the SAME space with the SAME cover now shows the identity card.
    await request.patch('/api/settings/space/example', { data: { card_source: 'og' } })
    await triggerBuild(request)
    const space = await (await request.get('/api/spaces/example')).json()
    expect(space.card_source).toBe('og')
    expect(space.cover).toBe('probe-cover.jpg') // cover still set — og overrides, doesn't clear it

    await page.goto('/?_cb=' + Date.now())
    await expect(exampleCard().locator('.card-body')).toHaveAttribute('data-face', 'og')
    await expect(exampleCard().locator('img.card-media')).toHaveAttribute('src', /og-image\.png$/)

    // 3. Cleanup.
    await request.patch('/api/settings/space/example', { data: { cover: null, card_source: null } })
  })
})
