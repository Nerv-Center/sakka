import { rebuild as triggerBuild } from './_build'
import { test, expect } from './fixtures'


test.describe('Card patterns', { tag: '@heavy' }, () => {
  test.describe.configure({ mode: 'serial' })

  test('Editorial section persists on a space portal and renders on the space page', async ({ page, request }) => {
    // 1. Set the space's portal sections to [post_editorial].
    const putRes = await request.patch('/api/settings/space/example', {
      data: { sections: JSON.stringify([{ type: 'post_editorial' }]) },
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
    //    space_index.html dispatches a `post_editorial` section through the
    //    generic partials/section.html (no bespoke partial), which emits the
    //    `.section--editorial` container + a `.section-item` per post with an
    //    `.item-title` slot. The scaffold ships posts, so an item exists.
    await page.goto('/blogs/example/')
    const section = page.locator('.section--editorial')
    await expect(section).toBeVisible({ timeout: 10_000 })
    // The item renders if there are posts; scaffold has real posts.
    await expect(section.locator('.section-item').first()).toBeVisible()
    // Assert the title has actual content — `.toBeVisible()` alone would pass
    // even if `{{ post.title }}` rendered empty. /\S/ = at least one non-space char.
    const title = section.locator('.item-title').first()
    await expect(title).toHaveText(/\S/)

    // Regression: the whole item is an <a>, so the theme's a:hover underline and
    // accent color used to bleed into the title — it read as a plain blue link.
    // Editorial must stay editorial: dark title, no underline, even on hover.
    const card = section.locator('.section-item').first()
    await card.hover()
    await expect(title).toHaveCSS('text-decoration-line', 'none')
    await expect(title).toHaveCSS('color', 'rgb(34, 34, 34)') // --fg, not the accent link color

    // 5. Cleanup: clear sections (falls back to the default preset).
    await request.patch('/api/settings/space/example', { data: { sections: JSON.stringify([]) } })
  })
})
