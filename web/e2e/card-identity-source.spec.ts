import { test, expect } from './fixtures'

// POST /api/build with retry — same pattern as card-identity.spec.ts.
async function triggerBuild(request: any) {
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
  // cover". With a cover present, source=auto shows the cover, but source=og forces
  // the generated identity card instead. The cover filename need not be a real file —
  // we assert which card ELEMENT the server renders, not that the image loads (the
  // e2e instance ships no media, so a probe filename exercises the cover leg).
  //
  // Assertions read the freshly built homepage via the `request` fixture (a separate
  // APIRequestContext that does NOT use the browser HTTP cache — the static homepage
  // is served with max-age, so a browser-cached page.goto would be stale after a
  // rebuild). `example` is the only space the test puts in feature mode, so the
  // feature-* classes on the homepage are uniquely its card.
  // FIXME (superseded): asserts the removed `space-card--feature` / `feature-cover` /
  // `feature-identity` structure. The source axis (card_source=og overrides a cover)
  // still holds in the resolver; the universal partial now emits `.card-body[data-face="og"]`
  // vs `[data-face="cover"]`. A retarget must publish+list the space — the home grid hides unlisted.
  test.fixme('source=og overrides a cover; auto uses it', async ({ request }) => {
    // 1. Cover + feature + auto → the cover card renders.
    await request.put('/api/spaces/example/settings', {
      data: { cover: 'probe-cover.jpg', card_source: '' },
    })
    await triggerBuild(request)
    // Assert on class names + the slash-free filename: Tera entity-encodes the URL's
    // slashes (`/media/...` → `&#x2F;media&#x2F;...`) in the raw markup, so matching a
    // slashed path against the HTML string would spuriously fail. `feature-cover` /
    // `feature-identity` are unique to example's feature card (the only feature space).
    let html = await (await request.get('/')).text()
    expect(html).toContain('space-card--feature')
    expect(html).toContain('feature-cover')
    expect(html).toContain('probe-cover.jpg')
    expect(html).not.toContain('feature-identity') // auto+cover → cover, not the identity card

    // 2. Force source=og — the SAME space with the SAME cover now shows the generated
    //    identity card instead of the cover (the override).
    await request.put('/api/spaces/example/settings', { data: { card_source: 'og' } })
    await triggerBuild(request)
    const space = await (await request.get('/api/spaces/example')).json()
    expect(space.card_source).toBe('og')
    expect(space.cover).toBe('probe-cover.jpg') // cover still set — og overrides, doesn't clear it

    html = await (await request.get('/')).text()
    expect(html).toContain('feature-identity') // og card rendered (unique to the og leg)
    expect(html).not.toContain('feature-cover') // og overrides — the cover element is gone
    expect(html).not.toContain('probe-cover.jpg') // the still-set cover is NOT rendered

    // 3. Cleanup.
    await request.put('/api/spaces/example/settings', { data: { cover: '', card_source: '' } })
  })
})
