// Card-style authoring: a theme author recreates a Chapter-like card entirely in
// the CMS — duplicate the built-in `chapter` into a new key, author the look as
// CSS, save, and confirm it lands in the theme's catalog and persists.
//
// Uses the per-worker isolated server (e2e/fixtures.ts): the admin session is
// pre-authenticated via storageState, and the scaffold ships `vanilla-base`
// (read-only) — so the test first creates a WRITABLE copy to author into.
import { test, expect } from './fixtures'

test.afterEach(async ({ request }) => {
  for (const slug of ['cardtest', 'cardsizetest', 'cardchild']) {
    const response = await request.delete(`/api/themes/${slug}`)
    expect(response.ok() || response.status() === 404).toBe(true)
  }
})

test('author a Chapter-like card, see it in the catalog, and persist it', async ({ page, baseURL }) => {
  // vanilla-base is the read-only built-in; author into a writable copy.
  const created = await page.request.post(`${baseURL}/api/themes`, {
    data: { name: 'cardtest', from: 'vanilla-base' },
  })
  expect(created.ok()).toBeTruthy()

  // Duplicate the built-in `chapter` into a fresh key.
  await page.goto('/_kanri/admin/themes/cardtest/cards/new?from=chapter')
  // Chapter's structure carried over: eyebrow / body / title.
  await expect(page.getByTestId('card-slot')).toHaveCount(3)

  await page.getByTestId('card-key').fill('mychapter')

  // Style is its own panel now — open it to reach the CSS editor.
  await page.getByRole('button', { name: 'Style' }).click()

  // Setting the key auto-rekeys the duplicated CSS selectors from the source
  // style to the new one, so the rules keep matching the card the live preview
  // renders — the author no longer hand-edits `space-card--chapter`. Wait for the
  // rekey to land (retrying matcher), then confirm the chapter selector is gone.
  const css = page.getByTestId('card-css')
  await expect(css).toHaveValue(/space-card--mychapter/)
  const original = await css.inputValue()
  expect(original).not.toContain('space-card--chapter')
  // Append a verifiable marker on top of the auto-rekeyed CSS. The Style panel is
  // CodeMirror; a hidden but real <textarea data-testid="card-css"> mirrors it
  // both ways. We push the edited CSS back through it (set value + dispatch
  // `input`, which the component routes into CodeMirror) — the same path a
  // .fill() drives, but visibility-independent for the sr-only mirror.
  const authored =
    original +
    '\n/* recreated-chapter-marker */\n.space-card--mychapter { outline: 2px solid #074db1; }'
  await css.evaluate((el, value) => {
    const ta = el as HTMLTextAreaElement
    ta.value = value
    ta.dispatchEvent(new Event('input', { bubbles: true }))
  }, authored)
  await expect(css).toHaveValue(/recreated-chapter-marker/)

  await page.getByRole('button', { name: /^save$/i }).click()

  // A successful save transitions the URL new -> the saved key.
  await expect(page).toHaveURL(/\/cards\/mychapter$/)

  // ...and the editor switches to edit mode IN PLACE, no reload. The route param
  // goes new -> mychapter on the SAME route, so the component is reused; if its
  // identity were read once in setup it would stay stuck in "create" mode. The
  // editable key field must be gone and the committed key shown statically.
  await expect(page.getByTestId('card-key')).toHaveCount(0)
  // `exact` so the breadcrumb's committed key isn't confused with the CodeMirror
  // CSS lines that mention `.space-card--mychapter` as a substring.
  await expect(page.getByText('mychapter', { exact: true })).toBeVisible()

  // It is now in the theme's catalog (the side effect that makes it pickable in Layout).
  const styles = await (await page.request.get(`${baseURL}/api/themes/cardtest/card-styles`)).json()
  expect((styles as Array<{ key: string }>).some(s => s.key === 'mychapter')).toBeTruthy()

  // The authored CSS persisted to disk (read it straight back through the API).
  const card = await (await page.request.get(`${baseURL}/api/themes/cardtest/cards/mychapter`)).json()
  expect(card.spec.style).toBe('mychapter')
  expect(card.spec.slots).toHaveLength(3)
  expect(card.css).toContain('recreated-chapter-marker')
  expect(card.css).toContain('space-card--mychapter')

  // And a hard reload of the editor restores the persisted state (edit mode).
  await page.goto('/_kanri/admin/themes/cardtest/cards/mychapter')
  await expect(page.getByTestId('card-slot')).toHaveCount(3)
  await page.getByRole('button', { name: 'Style' }).click()
  await expect(page.getByTestId('card-css')).toHaveValue(/recreated-chapter-marker/)
})

test('the built-in theme is read-only in the card editor', async ({ page }) => {
  // Authoring into vanilla-base must be blocked (it ships with the engine).
  await page.goto('/_kanri/admin/themes/vanilla-base/cards/chapter')
  // A read-only banner is shown and the Save action is disabled.
  await expect(page.getByText(/read-only/i)).toBeVisible()
})

test('changing one value of an inherited card keeps the other rules of its block', async ({ page, baseURL }) => {
  // A copy of terminal keeps `inherits = "vanilla-base"` and has no stylesheet of
  // its own, so `glass` comes from vanilla.
  const created = await page.request.post(`${baseURL}/api/themes`, {
    data: { name: 'cardchild', from: 'terminal' },
  })
  expect(created.ok()).toBeTruthy()
  const cardCss = async () =>
    (await (await page.request.get(`${baseURL}/api/themes/cardchild/cards/glass`)).json()).css as string
  expect(await cardCss()).toContain('min-height: 16rem;')

  await page.goto('/_kanri/admin/themes/cardchild/cards/glass')
  await page.getByRole('button', { name: 'Style' }).click()
  await expect(page.getByTestId('card-css')).toHaveValue(/min-height: 16rem;/)

  await page.getByRole('button', { name: 'Size', exact: true }).click()
  await page.getByRole('button', { name: /Portrait/ }).click()
  await page.getByRole('button', { name: /^save$/i }).click()

  await expect.poll(cardCss, { timeout: 10000 }).toContain('aspect-ratio: 3/4')
  const saved = await cardCss()
  expect(saved).toContain('min-height: 16rem;')
  expect(saved).toContain('justify-content: flex-end;')

  // And the saved block is what the editor loads next time.
  await page.goto('/_kanri/admin/themes/cardchild/cards/glass')
  await page.getByRole('button', { name: 'Style' }).click()
  await expect(page.getByTestId('card-css')).toHaveValue(/min-height: 16rem;/)
})

test('the preview frame fits a tall card and shrinks for a short one (no scroll)', async ({ page, baseURL }) => {
  // The preview frame auto-sizes to the rendered card so it never scrolls. The
  // trap this guards against: measuring `documentElement.scrollHeight` ratchets —
  // the root element's scrollHeight is clamped to at least the iframe viewport, so
  // the frame would grow for a tall card but never shrink back for a short one,
  // leaving a tall frame wrapped around a short card (the scroll-overflow the user
  // hit). We measure the body instead; this proves the frame tracks both ways.
  const created = await page.request.post(`${baseURL}/api/themes`, {
    data: { name: 'cardsizetest', from: 'vanilla-base' },
  })
  expect(created.ok()).toBeTruthy()

  await page.goto('/_kanri/admin/themes/cardsizetest/cards/new?from=chapter')
  await expect(page.getByTestId('card-slot')).toHaveCount(3)

  // Open the Size panel (the normal layout — one .card-frame — renders the preview).
  // `exact` so the activity-bar "Size" button isn't confused with the back-button
  // breadcrumb, whose name (the theme) can contain "size" as a substring.
  await page.getByRole('button', { name: 'Size', exact: true }).click()

  // Reads the live frame + iframe-content geometry. The srcdoc is same-origin, so
  // the body's true content height is readable from the parent document.
  const geom = () =>
    page.evaluate(() => {
      const frame = document.querySelector('.card-frame') as HTMLElement | null
      const canvas = frame?.parentElement as HTMLElement | null
      const iframe = document.querySelector('.card-iframe') as HTMLIFrameElement | null
      const body = iframe?.contentDocument?.body
      return {
        frameH: frame ? Math.round(frame.getBoundingClientRect().height) : 0,
        frameTarget: frame?.style.height ?? '',
        frameMaxH: frame ? getComputedStyle(frame).maxHeight : '',
        canvasH: canvas ? Math.round(canvas.getBoundingClientRect().height) : 0,
        contentH: body ? body.scrollHeight : 0,
        iframeClientH: iframe ? iframe.clientHeight : 0,
      }
    })

  // Portrait (3:4): a tall card. The frame must grow to wrap it with no overflow.
  await page.getByRole('button', { name: /Portrait/ }).click()
  let portrait = await geom()
  await expect.poll(async () => {
    portrait = await geom()
    return {
      ...portrait,
      fits: portrait.frameH > 450 && portrait.contentH <= portrait.iframeClientH + 1,
    }
  }, { timeout: 10000 }).toMatchObject({ fits: true })

  // Landscape (16:9): a short card. The frame must SHRINK back — the ratchet bug
  // would have kept it at the portrait height with the card stranded in empty space.
  await page.getByRole('button', { name: /Landscape/ }).click()
  let landscape = await geom()
  await expect.poll(async () => {
    landscape = await geom()
    return {
      ...landscape,
      fits: landscape.frameH < 400
        && landscape.frameH < portrait.frameH - 100
        && landscape.contentH <= landscape.iframeClientH + 1,
    }
  }, { timeout: 10000 }).toMatchObject({ fits: true })
})
