// Section-style authoring: a theme author recreates an Editorial-like post
// section entirely in the CMS — duplicate the built-in `editorial` into a new
// key, author the look as CSS, save, and confirm it lands in the theme's section
// catalog and persists. The section analogue of card-authoring.spec.ts.
//
// Uses the per-worker isolated server (e2e/fixtures.ts): the admin session is
// pre-authenticated via storageState, and the scaffold ships `vanilla-base`
// (read-only) — so the test first creates a WRITABLE copy to author into.
import { test, expect } from './fixtures'

test.afterEach(async ({ request }) => {
  const response = await request.delete('/api/themes/sectiontest')
  expect(response.ok() || response.status() === 404).toBe(true)
})

test('author an Editorial-like section, see it in the catalog, and persist it', async ({ page, baseURL }) => {
  // vanilla-base is the read-only built-in; author into a writable copy.
  const created = await page.request.post(`${baseURL}/api/themes`, {
    data: { name: 'sectiontest', from: 'vanilla-base' },
  })
  expect(created.ok()).toBeTruthy()

  // Duplicate the built-in `editorial` section into a fresh key.
  await page.goto('/_kanri/admin/themes/sectiontest/sections/new?from=editorial')
  // Editorial's per-post item carried over: body / eyebrow / title / desc.
  await expect(page.getByTestId('card-slot')).toHaveCount(4)

  await page.getByTestId('section-key').fill('myeditorial')

  // Style is its own panel — open it to reach the CSS editor.
  await page.getByRole('button', { name: 'Style' }).click()

  // Setting the key auto-rekeys the duplicated CSS selectors from the source
  // style to the new one, so the rules keep matching the section the live preview
  // renders — the author no longer hand-edits `.section--editorial`. Wait for the
  // rekey to land (retrying matcher), then confirm the editorial selector is gone.
  const css = page.getByTestId('card-css')
  await expect(css).toHaveValue(/section--myeditorial/)
  const original = await css.inputValue()
  expect(original).not.toContain('section--editorial')
  // Append a verifiable marker on top of the auto-rekeyed CSS. The Style panel is
  // CodeMirror; a hidden but real <textarea data-testid="card-css"> mirrors it
  // both ways. We push the edited CSS back through it (set value + dispatch
  // `input`, which the component routes into CodeMirror) — the same path a
  // .fill() drives, but visibility-independent for the sr-only mirror.
  const authored =
    original +
    '\n/* recreated-editorial-marker */\n.section--myeditorial { outline: 2px solid #074db1; }'
  await css.evaluate((el, value) => {
    const ta = el as HTMLTextAreaElement
    ta.value = value
    ta.dispatchEvent(new Event('input', { bubbles: true }))
  }, authored)
  await expect(css).toHaveValue(/recreated-editorial-marker/)

  await page.getByRole('button', { name: /^save$/i }).click()

  // A successful save transitions the URL new -> the saved key.
  await expect(page).toHaveURL(/\/sections\/myeditorial$/)

  // ...and the editor switches to edit mode IN PLACE, no reload. The route param
  // goes new -> myeditorial on the SAME route, so the component is reused; if its
  // identity were read once in setup it would stay stuck in "create" mode. The
  // editable key field must be gone and the committed key shown statically.
  await expect(page.getByTestId('section-key')).toHaveCount(0)
  // `exact` so the breadcrumb's committed key isn't confused with the CodeMirror
  // CSS lines that mention `.section--myeditorial` as a substring.
  await expect(page.getByText('myeditorial', { exact: true })).toBeVisible()

  // It is now in the theme's section catalog (the side effect that makes it
  // pickable as a section style). The catalog returns plain style keys.
  const styles = await (await page.request.get(`${baseURL}/api/themes/sectiontest/section-styles`)).json()
  expect((styles as string[]).includes('myeditorial')).toBeTruthy()

  // The authored spec + CSS persisted to disk (read it straight back via the API).
  const section = await (await page.request.get(`${baseURL}/api/themes/sectiontest/sections/myeditorial`)).json()
  expect(section.spec.style).toBe('myeditorial')
  expect(section.spec.slots).toHaveLength(4)
  expect(section.css).toContain('recreated-editorial-marker')
  expect(section.css).toContain('section--myeditorial')

  // And a hard reload of the editor restores the persisted state (edit mode).
  await page.goto('/_kanri/admin/themes/sectiontest/sections/myeditorial')
  await expect(page.getByTestId('card-slot')).toHaveCount(4)
  await page.getByRole('button', { name: 'Style' }).click()
  await expect(page.getByTestId('card-css')).toHaveValue(/recreated-editorial-marker/)
})

test('the built-in theme is read-only in the section editor', async ({ page }) => {
  // Authoring into vanilla-base must be blocked (it ships with the engine).
  await page.goto('/_kanri/admin/themes/vanilla-base/sections/editorial')
  // A read-only banner is shown and the Save action is disabled.
  await expect(page.getByText(/read-only/i)).toBeVisible()
})
