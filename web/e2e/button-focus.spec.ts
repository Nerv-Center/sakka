import { rebuild } from './_build'
import { test, expect, type Locator, type Page } from './fixtures'
import { apiBase, apiFetch, cookie, ensureNotesSpace, png, resizeViewport, seedPost, tokenColour } from './_helpers'

/** A note, so the Typst editor's rail and tabs are on screen; blog posts open in the visual editor. */
const NOTE_EDITOR = '/write/focus-notes-e2e/general/focus-note'
async function seedNote() {
  await ensureNotesSpace('focus-notes-e2e', 'Focus Notes E2E')
  await seedPost('focus-note', 'Focus Note', { space: 'focus-notes-e2e' })
}

/** Press Tab until `target` has focus, the way a keyboard user reaches it. */
async function tabTo(page: Page, target: Locator) {
  for (let presses = 0; presses < 100; presses++) {
    if (await target.evaluate(el => el === document.activeElement)) return
    await page.keyboard.press('Tab')
  }
  throw new Error(`Tab never reached ${target}`)
}

/** The outline and shadow a control draws while it has focus. */
function focusStyle(control: Locator) {
  return control.evaluate(el => {
    const style = getComputedStyle(el)
    return { outline: `${style.outlineStyle} ${style.outlineWidth} ${style.outlineColor}`, shadow: style.boxShadow }
  })
}

/**
 * The contrast ratio between a control's focus ring and the colour it is drawn
 * on: the control's own background for a ring inside its edge, else the first
 * opaque background around it. A focus indicator needs 3:1.
 */
function ringContrast(control: Locator) {
  return control.evaluate(async el => {
    // Controls with a colour or `all` transition animate into their focus style.
    await Promise.all(el.getAnimations().map(animation => animation.finished))
    const channels = (colour: string) => (colour.match(/[\d.]+/g) ?? []).map(Number)
    const luminance = ([r, g, b]: number[]) => [r!, g!, b!]
      .map(v => v / 255).map(v => v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)
      .reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i]!, 0)
    const style = getComputedStyle(el)
    let fill = ''
    for (let surface: Element | null = parseFloat(style.outlineOffset) < 0 ? el : el.parentElement; surface; surface = surface.parentElement) {
      fill = getComputedStyle(surface).backgroundColor
      if ((channels(fill)[3] ?? 1) === 1) break
    }
    const [a, b] = [luminance(channels(style.outlineColor)), luminance(channels(fill))]
    return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)
  })
}

/** How many pixels of a control's focus outline the containers that clip their overflow cut off, on its worst side. */
function ringCut(control: Locator) {
  return control.evaluate(async el => {
    // A control with an `all` transition animates its outline into place.
    await Promise.all(el.getAnimations().map(animation => animation.finished))
    const style = getComputedStyle(el)
    const grow = parseFloat(style.outlineOffset) + parseFloat(style.outlineWidth)
    const box = el.getBoundingClientRect()
    let cut = 0
    for (let clip = el.parentElement; clip; clip = clip.parentElement) {
      const s = getComputedStyle(clip)
      if (s.overflowX === 'visible' && s.overflowY === 'visible') continue
      const r = clip.getBoundingClientRect()
      cut = Math.max(cut,
        r.left + parseFloat(s.borderLeftWidth) - (box.left - grow),
        r.top + parseFloat(s.borderTopWidth) - (box.top - grow),
        box.right + grow - (r.right - parseFloat(s.borderRightWidth)),
        box.bottom + grow - (r.bottom - parseFloat(s.borderBottomWidth)))
    }
    return cut
  })
}

for (const colorScheme of ['light', 'dark'] as const) {
  test(`admin buttons show the focus ring when reached with Tab in ${colorScheme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme })
    await page.goto('/_kanri/admin/users')
    const ring = `solid 2px ${await tokenColour(page, '--admin-accent')}`

    // An IconButton in a user's row.
    const remove = page.getByRole('row').getByRole('button', { name: /^Delete / }).first()
    await tabTo(page, remove)
    expect((await focusStyle(remove)).outline, 'Delete user icon').toBe(ring)

    // Its dialog has a btn-secondary and a btn-danger.
    await page.keyboard.press('Enter')
    const dialog = page.getByRole('dialog')
    for (const name of ['Cancel', 'Delete']) {
      const button = dialog.getByRole('button', { name, exact: true })
      await tabTo(page, button)
      expect((await focusStyle(button)).outline, `dialog ${name}`).toBe(ring)
    }
    await dialog.getByRole('button', { name: 'Cancel', exact: true }).click()
  })
}

test('buttons on the dark rails and bars draw a focus ring that shows on them', async ({ page }) => {
  // In light mode the accent is a navy close to the rails' own.
  await page.emulateMedia({ colorScheme: 'light' })
  await seedNote()
  // A file to select, so the media page shows its selection bar.
  const file = `focus-bar-${process.pid}.png`
  const form = new FormData()
  form.append('space', 'example')
  form.append('file', new Blob([png(64, 40)], { type: 'image/png' }), file)
  const uploaded = await fetch(`${apiBase()}/media`, { method: 'POST', headers: { Cookie: cookie() }, body: form })
  expect(uploaded.ok, await uploaded.text()).toBe(true)
  try {
    const checks: [string, string, (page: Page) => Locator, ((page: Page) => Promise<void>)?][] = [
      ['main rail', '/admin/dashboard', p => p.getByTestId('kanri-rail-spaces')],
      ['settings rail', '/settings/editor', p => p.getByTestId('shell-rail-item-appearance')],
      ['Typst editor rail', NOTE_EDITOR, p => p.getByTestId('left-rail-back')],
      ['media selection bar', '/admin/media', p => p.getByRole('button', { name: 'Select all visible', exact: true }), async p => {
        await p.getByRole('button', { name: 'Select', exact: true }).click()
        await p.getByText(file).first().click()
      }],
    ]
    for (const [name, screen, control, open] of checks) {
      await page.goto(`/_kanri${screen}`)
      await open?.(page)
      await tabTo(page, control(page))
      expect.soft(await ringContrast(control(page)), name).toBeGreaterThanOrEqual(3)
    }
  } finally {
    // The upload's image variants are made in the background and hold the file
    // until they finish, so the delete answers 409 until then.
    await expect.poll(async () => (await apiFetch(`/media/${encodeURIComponent(`example/${file}`)}`, { method: 'DELETE' })).status,
      { timeout: 10_000 }).not.toBe(409)
  }

  // The strong ring setting keeps the colour.
  await page.goto('/_kanri/admin/dashboard')
  await page.evaluate(() => document.documentElement.setAttribute('data-focus-ring', 'strong'))
  const spaces = page.getByTestId('kanri-rail-spaces')
  await tabTo(page, spaces)
  expect(await ringContrast(spaces), 'main rail, strong ring').toBeGreaterThanOrEqual(3)
})

test('focus rings in segmented controls and tab strips are not cut off', async ({ page }) => {
  // Each control sits in a container that clips what overflows it, the tab
  // strips only where they scroll on a narrow window. Phones show the menu
  // instead of the top bar tabs, so those are checked just above phone width.
  await seedNote()
  const checks: [string, string, number, (page: Page) => Locator][] = [
    ['segmented control', '/admin/firewall/rules', 1280, p => p.getByRole('radio', { name: 'Allow', exact: true }).first()],
    ['number stepper', '/admin/settings/general', 1280, p => p.getByTestId('stepper-inc').first()],
    ['storage switch', '/admin/dashboard', 1280, p => p.getByRole('button', { name: 'Current', exact: true })],
    ['theme mode switch', '/admin/themes/vanilla-base/style', 1280, p => p.getByRole('button', { name: 'Dark', exact: true })],
    ['preview tab', '/admin/layout', 1280, p => p.getByRole('button', { name: 'Homepage', exact: true })],
    ['Typst editor tab', NOTE_EDITOR, 1280, p => p.getByTestId('tab-editor')],
    ['top bar tab', '/admin/dashboard', 700, p => p.getByTestId('kanri-tab-customize')],
    ['settings rail item', '/settings/editor', 390, p => p.getByTestId('shell-rail-item-editor')],
  ]
  for (const [name, screen, width, control] of checks) {
    await resizeViewport(page, { width, height: width < 800 ? 844 : 900 })
    await page.goto(`/_kanri${screen}`)
    await tabTo(page, control(page))
    // A 1px cut still leaves half of the 2px ring: the top bar tabs overhang
    // their strip by 1px to sit on the header's border.
    expect.soft(await ringCut(control(page)), name).toBeLessThanOrEqual(1)
  }
})

test('focus rings on the firewall pages and the posts table are not cut off', async ({ page }) => {
  // Links and table headers in containers that clip what overflows them.
  const checks: [string, string, (page: Page) => Locator][] = [
    ['firewall tab', '/admin/firewall', p => p.getByTestId('fw-tab-rules')],
    ['firewall stat tile', '/admin/firewall', p => p.getByTestId('fw-layer-manual')],
    ['firewall countries row', '/admin/firewall/automated', p => p.getByTestId('fw-countries-row').first()],
    ['posts sort header', '/admin/posts', p => p.getByRole('button', { name: 'Title', exact: true }).first()],
  ]
  for (const [name, screen, control] of checks) {
    await page.goto(`/_kanri${screen}`)
    if (name === 'firewall tab') {
      // Only the selected tab is in the Tab order; the arrow key moves focus to the next one.
      await tabTo(page, page.getByTestId('fw-tab-dashboard'))
      await page.keyboard.press('ArrowRight')
    } else {
      await tabTo(page, control(page))
    }
    expect.soft((await focusStyle(control(page))).outline, name).toMatch(/^solid 2px/)
    expect.soft(await ringCut(control(page)), name).toBeLessThanOrEqual(1)
  }

  // A disclosure section draws its ring as a shadow; inside the card that clips it.
  await page.goto('/_kanri/admin/settings/bot-protection')
  const disclosure = page.getByRole('button', { name: 'robots.txt' }).first()
  await tabTo(page, disclosure)
  expect.soft((await focusStyle(disclosure)).shadow, 'disclosure section').toContain('inset')
})

test('a settings rail item reached with Tab on a phone scrolls fully into view', async ({ page }) => {
  // On a phone the rail is a strip that scrolls sideways; Appearance starts
  // partly past its right edge.
  await resizeViewport(page, { width: 390, height: 844 })
  await page.goto('/_kanri/settings/editor')
  const appearance = page.getByTestId('shell-rail-item-appearance')
  await tabTo(page, appearance)
  expect(await ringCut(appearance)).toBeLessThanOrEqual(1)
})

test('the strong focus ring keeps rings inside controls whose container clips them', async ({ page }) => {
  const checks: [string, string, number, (page: Page) => Locator][] = [
    ['segmented control', '/admin/firewall/rules', 1280, p => p.getByRole('radio', { name: 'Allow', exact: true }).first()],
    ['top bar tab', '/admin/dashboard', 700, p => p.getByTestId('kanri-tab-customize')],
  ]
  for (const [name, screen, width, control] of checks) {
    await resizeViewport(page, { width, height: width < 800 ? 844 : 900 })
    await page.goto(`/_kanri${screen}`)
    await page.evaluate(() => document.documentElement.setAttribute('data-focus-ring', 'strong'))
    await tabTo(page, control(page))
    expect.soft((await focusStyle(control(page))).outline, name).toMatch(/^solid 3px/)
    // At least 1px of the 3px ring stays on every side.
    expect.soft(await ringCut(control(page)), name).toBeLessThanOrEqual(2)
  }
})

test('a focus ring drawn inside a filled button shows on the fill', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'light' })
  // The selected segment is filled with the accent.
  await page.goto('/_kanri/admin/firewall/rules')
  const all = page.getByRole('radio', { name: 'All', exact: true }).first()
  await tabTo(page, all)
  expect.soft(await ringContrast(all), 'selected segment').toBeGreaterThanOrEqual(3)

  // The theme style editor fills its selected Dark button with the rail colour.
  await page.goto('/_kanri/admin/themes/vanilla-base/style')
  const dark = page.getByRole('button', { name: 'Dark', exact: true })
  await dark.click()
  // Back to it with the keyboard, so it draws the focus ring.
  await page.keyboard.press('Shift+Tab')
  await page.keyboard.press('Tab')
  await expect(dark).toBeFocused()
  expect.soft(await ringContrast(dark), 'selected theme mode').toBeGreaterThanOrEqual(3)

  // The strong ring setting keeps the ring inside and its colour.
  await page.evaluate(() => document.documentElement.setAttribute('data-focus-ring', 'strong'))
  await page.keyboard.press('Shift+Tab')
  await page.keyboard.press('Tab')
  expect.soft(await ringContrast(dark), 'selected theme mode, strong ring').toBeGreaterThanOrEqual(3)
  await page.goto('/_kanri/admin/firewall/rules')
  await page.evaluate(() => document.documentElement.setAttribute('data-focus-ring', 'strong'))
  await tabTo(page, all)
  expect.soft(await ringContrast(all), 'selected segment, strong ring').toBeGreaterThanOrEqual(3)
})

test('range sliders and the firewall rules search show the focus ring', async ({ page }) => {
  await page.goto('/_kanri/admin/settings/media')
  const ring = `solid 2px ${await tokenColour(page, '--admin-accent')}`
  const slider = page.getByRole('slider', { name: 'Quality', exact: true }).first()
  await tabTo(page, slider)
  expect.soft((await focusStyle(slider)).outline, 'slider').toBe(ring)

  await page.goto('/_kanri/admin/firewall/rules')
  const search = page.getByTestId('fw-rule-search')
  await tabTo(page, search)
  // The input has no border of its own, so the ring goes round the search field.
  expect.soft((await focusStyle(search.locator('xpath=..'))).outline, 'rules search').toBe(ring)
})

test.describe('Pages list row menu', () => {
  const slug = 'e2e-focus-ring'

  // Cleanup runs as its own step, so a failed rebuild is reported apart from
  // the test's own failure. A page delete closes the public site until the
  // next build, so later specs on this worker would read 503 pages.
  test.afterEach(async ({ page }) => {
    await page.request.delete(`/api/admin/pages/${slug}`)
    await rebuild(page.request)
  })

  test('the Pages list row menu button draws the focus ring once', async ({ page }) => {
    await page.request.delete(`/api/admin/pages/${slug}`).catch(() => {})
    const created = await page.request.post('/api/admin/pages', { data: { slug, title: 'Focus ring', template: 'blank-block' } })
    expect(created.ok()).toBe(true)
    await page.goto('/_kanri/admin/pages')
    const remove = page.locator('tbody tr', { hasText: 'Focus ring' }).getByRole('button', { name: 'Actions', exact: true })
    await tabTo(page, remove)
    // The outline, with no second ring drawn as a shadow around it.
    expect(await focusStyle(remove)).toEqual({ outline: `solid 2px ${await tokenColour(page, '--admin-accent')}`, shadow: 'none' })
  })
})
