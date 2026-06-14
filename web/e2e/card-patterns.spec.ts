import { test, expect } from './fixtures'

// POST /api/build with retry — identical to the pattern in admin-bar.spec.ts.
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

test.describe('Card patterns', { tag: '@heavy' }, () => {
  test.describe.configure({ mode: 'serial' })

  // FIXME (superseded): this drove the chapter look from a per-space `cover_display`,
  // but the home grid is container-uniform now — the chapter style is the spaces
  // section's `card_style`, rendered through the universal CardSpec partial (the
  // plaque is `.card-title`, the kicker `.card-eyebrow`, the cover-less nameplate
  // `.card-nameplate`), and per-space `cover_display` no longer reaches the grid.
  // Per-space card *structure* is a later capability. Chapter rendering is covered
  // by the Rust render test + MCP verification; retarget this to the section
  // `card_style` path (and the new classes) when per-space structure lands.
  test.fixme('Chapter preset persists on a space and renders on the homepage', async ({ page, request }) => {
    // 1. Write settings.
    const putRes = await request.put('/api/spaces/example/settings', {
      data: { cover_display: 'chapter', card_label: 'Chapter 1', accent_color: '#21bc6b' },
    })
    expect(putRes.ok()).toBe(true)

    // 2. API read-back: fields persisted to the DB.
    const space = await (await request.get('/api/spaces/example')).json()
    expect(space.cover_display).toBe('chapter')
    expect(space.card_label).toBe('Chapter 1')
    expect(space.accent_color).toBe('#21bc6b')

    // 3. Rebuild so the static homepage reflects the new card style.
    await triggerBuild(request)

    // 4. Public homepage: chapter card rendered with kicker + plaque.
    //    The scaffold "example" space is a blog → base_path = /blogs/example.
    //    home_spaces.html emits .space-card--chapter when cover_display=="chapter"
    //    and cc.frame=="panel" (the chapter preset defaults cc.frame to "panel").
    await page.goto('/')
    const card = page.locator('.space-card--chapter')
    await expect(card).toBeVisible({ timeout: 10_000 })
    await expect(card.locator('.chapter-plaque')).toHaveText('Example')
    await expect(card.locator('.chapter-kicker')).toHaveText('Chapter 1')

    // 5. Cleanup.
    await request.put('/api/spaces/example/settings', {
      data: { cover_display: '', card_label: '', accent_color: '' },
    })
  })

  test('Editorial section persists on a space portal and renders on the space page', async ({ page, request }) => {
    // 1. Set the space's portal sections to [post_editorial].
    const putRes = await request.put('/api/spaces/example/settings', {
      data: { sections: [{ type: 'post_editorial' }] },
    })
    expect(putRes.ok()).toBe(true)

    // 2. API read-back: the section was stored.
    const space = await (await request.get('/api/spaces/example')).json()
    expect(
      Array.isArray(space.sections) && space.sections.some((s: { type: string }) => s.type === 'post_editorial'),
    ).toBe(true)

    // 3. Rebuild so the static space-index page reflects the new section.
    await triggerBuild(request)

    // 4. Public space page: editorial section rendered.
    //    The scaffold "example" space is a blog → URL = /blogs/example/
    //    space_index.html includes section_post_editorial.html when
    //    section.section_type == "post_editorial", which emits .section-editorial.
    //    The scaffold ships with at least one post, so at least one .editorial-card exists.
    await page.goto('/blogs/example/')
    const section = page.locator('.section-editorial')
    await expect(section).toBeVisible({ timeout: 10_000 })
    // The editorial card renders if there are posts; scaffold has real posts.
    await expect(section.locator('.editorial-card').first()).toBeVisible()
    // Assert the title has actual content — `.toBeVisible()` alone would pass
    // even if `{{ post.title }}` rendered empty. /\S/ = at least one non-space char.
    const title = section.locator('.editorial-title').first()
    await expect(title).toHaveText(/\S/)

    // Regression: the whole card is an <a>, so the theme's a:hover underline and
    // accent color used to bleed into the title — it read as a plain blue link.
    // Editorial type must stay editorial: dark title, no underline, even on hover.
    const card = section.locator('.editorial-card').first()
    await card.hover()
    await expect(title).toHaveCSS('text-decoration-line', 'none')
    await expect(title).toHaveCSS('color', 'rgb(34, 34, 34)') // --fg, not the accent link color

    // 5. Cleanup: clear sections (falls back to the default preset).
    await request.put('/api/spaces/example/settings', { data: { sections: [] } })
  })
})
