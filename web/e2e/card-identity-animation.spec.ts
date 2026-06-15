import { test, expect } from './fixtures'

// POST /api/build with retry — same pattern as the sibling card-identity specs.
async function triggerBuild(request: any) {
  for (let i = 0; i < 5; i++) {
    const r = await request.post('/api/build')
    if (r.ok()) return
    if (i < 4) await new Promise(s => setTimeout(s, 2000 * (i + 1)))
    else throw new Error(`Build failed (${r.status()}): ${await r.text()}`)
  }
}

test.describe('Card identity — animation source', { tag: '@heavy' }, () => {
  test.describe.configure({ mode: 'serial' })

  // Assertions read the freshly built homepage via the `request` fixture (no browser
  // HTTP cache; the homepage is served with max-age) and match on the class name —
  // `fx-aurora` / `feature-anim` are unique to example's animation card (the only
  // feature space the test configures).
  // FIXME (superseded): the homepage-render assertions target the removed
  // `space-card--feature` / `feature-anim` structure. The write-boundary contract
  // (card_source=animation persists; an unknown animation id is rejected 400) still
  // holds and is covered by the API/resolver unit tests. The partial now emits
  // `.card-body[data-face="animation"]`; a retarget must publish+list the space —
  // the home grid hides unlisted.
  test.fixme('animation source renders the chosen fx; unknown ids are rejected', async ({ request }) => {
    // 1. feature + source=animation + a known curated id.
    const put = await request.put('/api/spaces/example/settings', {
      data: { card_source: 'animation', card_animation: 'aurora' },
    })
    expect(put.ok()).toBe(true)
    await triggerBuild(request)

    const space = await (await request.get('/api/spaces/example')).json()
    expect(space.card_source).toBe('animation')
    expect(space.card_animation).toBe('aurora')

    // 2. The card renders the animation element, not a cover/identity image.
    const html = await (await request.get('/')).text()
    expect(html).toContain('space-card--feature')
    expect(html).toContain('feature-anim')
    expect(html).toContain('fx-aurora')
    expect(html).not.toContain('feature-cover')
    expect(html).not.toContain('feature-identity')

    // 3. The catalog is authoritative at the write boundary: an unknown animation id
    //    is rejected (400), not silently stored.
    const bad = await request.put('/api/spaces/example/settings', { data: { card_animation: 'doesnotexist' } })
    expect(bad.status()).toBe(400)
    // ...and the stored value is unchanged.
    const after = await (await request.get('/api/spaces/example')).json()
    expect(after.card_animation).toBe('aurora')

    // 4. Cleanup.
    await request.put('/api/spaces/example/settings', { data: { card_source: '', card_animation: '' } })
  })
})
