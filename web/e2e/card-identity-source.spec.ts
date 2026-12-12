import { rebuild as triggerBuild } from './_build'
import { deleteMedia, png } from './_helpers'
import { test, expect } from './fixtures'


test.describe('Card identity — source axis', { tag: '@heavy' }, () => {
  test.describe.configure({ mode: 'serial' })

  // An explicit card_source decouples the visual from "do I have a cover".
  // source=auto with a cover shows the cover face; source=og forces the generated
  // identity card instead. The build draws a cover only when its file exists and
  // anyone may read it, so the test uploads a real image into `example`, a public
  // scaffold space that appears in the home grid.
  test('source=og overrides a cover; auto uses it', async ({ page, request }) => {
    const exampleCard = () => page.locator('a.space-card[href*="/blogs/example/"]')
    const filename = `probe-cover-${Date.now()}.png`
    const cover = `example/${filename}`

    const upload = await request.post('/api/media', {
      multipart: { space: 'example', file: { name: filename, mimeType: 'image/png', buffer: png(4, 4) } },
    })
    expect(upload.ok(), await upload.text()).toBe(true)

    try {
      // 1. Cover + auto → example's card shows the cover face.
      const setCover = await request.patch('/api/settings/space/example', {
        data: { cover, card_source: null },
      })
      expect(setCover.ok(), await setCover.text()).toBe(true)
      await triggerBuild(request)
      // Cache-bust the goto: the homepage is served with max-age, stale post-build otherwise.
      await page.goto('/?_cb=' + Date.now())
      await expect(exampleCard()).toBeVisible({ timeout: 10_000 })
      await expect(exampleCard().locator('.card-body')).toHaveAttribute('data-face', 'cover')
      await expect(exampleCard().locator('img.card-media')).toHaveAttribute('src', new RegExp(`${filename.replace(".", "\\.")}$`))

      // 2. source=og — the SAME space with the SAME cover now shows the identity card.
      const setOg = await request.patch('/api/settings/space/example', { data: { card_source: 'og' } })
      expect(setOg.ok(), await setOg.text()).toBe(true)
      await triggerBuild(request)
      const space = await (await request.get('/api/spaces/example')).json()
      expect(space.card_source).toBe('og')
      expect(space.cover).toBe(cover) // cover still set — og overrides, doesn't clear it

      await page.goto('/?_cb=' + Date.now())
      await expect(exampleCard().locator('.card-body')).toHaveAttribute('data-face', 'og')
      await expect(exampleCard().locator('img.card-media')).toHaveAttribute('src', /og-image\.png$/)
    } finally {
      await request.patch('/api/settings/space/example', { data: { cover: null, card_source: null } })
      await deleteMedia(cover)
    }
  })
})
