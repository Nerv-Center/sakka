import { test, expect, type Page, type Locator } from './fixtures'
import { apiBase, apiFetch, cookie, png, resizeViewport, tokenColour } from './_helpers'

// Wide enough to show how much room the photo gets.
const PNG = png(640, 400)

// What each test created, removed after it. Tests on one worker run one at a time.
const uploads: string[] = []
const remixIds: number[] = []

test.afterEach(async ({ page }) => {
  for (const id of remixIds.splice(0)) await page.request.delete(`/api/admin/remixes/${id}`)
  for (const stored of uploads.splice(0)) {
    // The upload's image variants are made in the background and hold the file
    // until they finish, so the delete answers 409 until then.
    let status = 0
    await expect.poll(async () => {
      status = (await apiFetch(`/media/${encodeURIComponent(stored)}`, { method: 'DELETE' })).status
      return status
    }, { timeout: 10_000 }).not.toBe(409)
    expect([200, 404], `delete ${stored}`).toContain(status)
  }
})

/**
 * Upload `name` to the example space, give it two remixes and open the Remix
 * editor for it. Remixes are listed by label, so "Banner" is selected.
 * Returns the stored file name, `example/<name>`.
 */
async function openRemixEditor(page: Page, name: string): Promise<string> {
  const form = new FormData()
  form.append('space', 'example')
  form.append('file', new Blob([PNG], { type: 'image/png' }), name)
  // Multipart sets its own Content-Type, so this is a plain fetch with the session cookie.
  const uploaded = await fetch(`${apiBase()}/media`, { method: 'POST', headers: { Cookie: cookie() }, body: form })
  expect(uploaded.ok, await uploaded.text()).toBe(true)
  const stored = `example/${name}`
  uploads.push(stored)
  for (const [label, focal] of [['Banner', '50% 40%'], ['Square crop', '68% 30%']]) {
    const created = await page.request.post('/api/admin/remixes', { data: { filename: stored, label, transforms: { focal } } })
    expect(created.ok(), await created.text()).toBe(true)
    remixIds.push((await created.json()).id)
  }
  await page.goto(`/_kanri/admin/media/remix/${encodeURIComponent(stored)}`)
  await expect(page.getByText(`Remix: ${stored}`, { exact: true })).toBeVisible()
  await expect(page.getByText('50% 40%', { exact: true })).toBeVisible()
  return stored
}

/** How many lines a control's content takes, its icon included. */
async function lineCount(control: Locator): Promise<number> {
  return control.evaluate(el => {
    const range = document.createRange()
    range.selectNodeContents(el)
    const middles = [...range.getClientRects()].filter(box => box.width > 0).map(box => box.top + box.height / 2)
    return 1 + Math.round((Math.max(...middles) - Math.min(...middles)) / parseFloat(getComputedStyle(el).lineHeight))
  })
}

/** The element that has keyboard focus, as `tag "name"`. */
async function focusedControl(page: Page): Promise<string> {
  return page.evaluate(() => {
    const el = document.activeElement
    if (!el || el === document.body) return 'nothing'
    return `${el.tagName.toLowerCase()} "${el.getAttribute('aria-label') ?? el.textContent?.trim() ?? ''}"`
  })
}

/** The editor's links, buttons and inputs that are under 44px in either direction. */
async function smallControls(editor: Locator): Promise<string[]> {
  return editor.evaluate(root =>
    [...root.querySelectorAll('a, button, input')]
      .filter(el => { const box = el.getBoundingClientRect(); return box.width > 0 && (box.width < 44 || box.height < 44) })
      .map(el => {
        const box = el.getBoundingClientRect()
        const name = el.getAttribute('aria-label') ?? el.textContent?.trim() ?? ''
        return `${el.tagName.toLowerCase()} "${name}" ${Math.round(box.width)}x${Math.round(box.height)}`
      }))
}

for (const colorScheme of ['light', 'dark'] as const) {
  test(`remix editor text follows the admin colours in ${colorScheme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme, reducedMotion: 'reduce' })
    await page.setViewportSize({ width: 1280, height: 900 })
    const stored = await openRemixEditor(page, `market-stall-${colorScheme}-${process.pid}.png`)

    // Text follows the admin colour tokens, so it reads in both schemes.
    const fg = await tokenColour(page, '--admin-fg')
    const muted = await tokenColour(page, '--admin-muted')
    await expect(page.getByText(`Remix: ${stored}`, { exact: true })).toHaveCSS('color', fg)
    // The back link holds only an icon, so it needs a name of its own.
    const back = page.getByRole('link', { name: 'Back to media', exact: true })
    await expect(back).toHaveAttribute('href', /\/media$/)
    await expect(back).toHaveCSS('color', muted)
    // So does each remix's delete button.
    await expect(page.getByRole('button', { name: 'Delete remix', exact: true })).toHaveCount(2)
    for (const label of ['Label', 'Focal point']) await expect(page.getByText(label, { exact: true })).toHaveCSS('color', muted)
    await expect(page.getByText('50% 40%', { exact: true })).toHaveCSS('color', fg)
    await expect(page.getByRole('button', { name: 'Reset to center', exact: true })).toHaveCSS('color', muted)
    await expect(page.getByText('Not used by any space.', { exact: true })).toHaveCSS('color', muted)
    // The selected remix reads against its tint; the others are muted.
    await expect(page.getByText('Banner', { exact: true })).toHaveCSS('color', fg)
    await expect(page.getByText('Square crop', { exact: true })).toHaveCSS('color', muted)
  })
}

test('remix editor top bar keeps its buttons whole on a phone', async ({ page }, testInfo) => {
  // A file name as long as cameras write them, so on a phone the title needs
  // the top bar's full width.
  const stored = await openRemixEditor(page, `2026-10-21-autumn-market-stall-front-view-${process.pid}.png`)
  const title = page.getByText(`Remix: ${stored}`, { exact: true })
  const back = page.getByRole('link', { name: 'Back to media', exact: true })
  const buttons = [page.getByRole('button', { name: 'New Remix', exact: true }), page.getByRole('button', { name: 'Save', exact: true })]

  for (const width of [1280, 390, 320]) {
    await resizeViewport(page, { width, height: width < 800 ? 844 : 900 })

    // The whole top bar stays on screen.
    await expect(back, `${width}px: back link`).toBeInViewport({ ratio: 1 })
    await expect(title, `${width}px: title`).toBeInViewport({ ratio: 1 })

    const titleBox = (await title.boundingBox())!
    for (const button of buttons) {
      const name = await button.textContent()
      await expect(button, `${width}px: ${name}`).toBeInViewport({ ratio: 1 })
      // The icon and the label stay on one line.
      expect(await lineCount(button), `${width}px: ${name} lines`).toBe(1)
      // On a wide screen the buttons sit beside the title. On a phone they
      // move below it instead of squeezing it.
      const box = (await button.boundingBox())!
      if (width === 1280) {
        expect(box.y, `${width}px: ${name} beside the title`).toBeLessThan(titleBox.y + titleBox.height)
        expect(box.y + box.height, `${width}px: ${name} beside the title`).toBeGreaterThan(titleBox.y)
      } else {
        expect(box.y, `${width}px: ${name} below the title`).toBeGreaterThanOrEqual(titleBox.y + titleBox.height)
      }
    }
    if (width < 800) await page.screenshot({ path: testInfo.outputPath(`remix-editor-${width}.png`) })
  }
})

test('remix editor gives its controls 44px touch targets on a phone', async ({ page }, testInfo) => {
  await openRemixEditor(page, `market-stall-touch-${process.pid}.png`)
  const editor = page.locator('.remix-editor')

  for (const width of [390, 320]) {
    await resizeViewport(page, { width, height: 844 })
    expect(await smallControls(editor), `${width}px: controls smaller than 44px`).toEqual([])
    await page.screenshot({ path: testInfo.outputPath(`remix-editor-touch-${width}.png`) })
  }

  // Without a remix the editor shows Create first remix instead.
  for (const id of remixIds.splice(0)) await page.request.delete(`/api/admin/remixes/${id}`)
  await page.reload()
  await expect(page.getByRole('button', { name: 'Create first remix', exact: true })).toBeVisible()
  expect(await smallControls(editor), '320px without a remix: controls smaller than 44px').toEqual([])
})

test('remix editor selects a remix from the keyboard', async ({ page }) => {
  await openRemixEditor(page, `market-stall-keys-${process.pid}.png`)
  const accent = await tokenColour(page, '--admin-accent')

  // Tab from the back link, the editor's first control, to the second remix.
  await page.getByRole('link', { name: 'Back to media', exact: true }).focus()
  const reached: string[] = []
  while (reached.length < 10 && reached.at(-1) !== 'button "Square crop"') {
    await page.keyboard.press('Tab')
    reached.push(await focusedControl(page))
  }
  expect(reached, 'controls reached with Tab').toContain('button "Square crop"')
  // The focused remix shows a ring in the admin accent colour, inside its row.
  const square = page.getByRole('button', { name: 'Square crop', exact: true })
  await expect(square).toHaveCSS('outline-style', 'solid')
  await expect(square).toHaveCSS('outline-color', accent)
  await expect(square).toHaveCSS('outline-offset', '-2px')

  // Enter selects it, so Settings shows its focal point.
  await page.keyboard.press('Enter')
  await expect(page.getByText('68% 30%', { exact: true })).toBeVisible()

  // The next Tab moves to its delete button, which shows the same ring.
  const deleteSquare = page.getByRole('button', { name: 'Delete remix', exact: true }).nth(1)
  await page.keyboard.press('Tab')
  await expect(deleteSquare).toBeFocused()
  await expect(deleteSquare).toHaveCSS('outline-style', 'solid')
  await expect(deleteSquare).toHaveCSS('outline-color', accent)
  await expect(deleteSquare).toHaveCSS('outline-offset', '-2px')
})

test('remix editor puts its panels below the photo on a phone', async ({ page }) => {
  await openRemixEditor(page, `market-stall-panels-${process.pid}.png`)
  const surface = page.locator('.kanri-surface')
  const photo = surface.locator('img')
  const remixes = page.getByRole('heading', { name: 'Remixes', exact: true })

  for (const width of [1280, 390, 320]) {
    await resizeViewport(page, { width, height: width < 800 ? 844 : 900 })

    // Nothing is pushed past the right edge of the screen.
    const offscreen = await surface.evaluate((root, right) =>
      [...root.querySelectorAll('*')]
        .filter(el => { const box = el.getBoundingClientRect(); return box.width > 0 && box.right > right + 1 })
        .map(el => `${el.tagName.toLowerCase()}.${[...el.classList].join('.')}`), width)
    expect(offscreen, `${width}px: elements past the right edge`).toEqual([])

    // The panels sit beside the photo on a wide screen. On a phone they move
    // under it, so the photo keeps most of the screen's width.
    const photoBox = (await photo.boundingBox())!
    const panelsBox = (await remixes.boundingBox())!
    if (width === 1280) {
      expect(panelsBox.x, `${width}px: panels beside the photo`).toBeGreaterThanOrEqual(photoBox.x + photoBox.width)
    } else {
      expect(photoBox.width, `${width}px: photo width`).toBeGreaterThan((await surface.boundingBox())!.width / 2)
      expect(panelsBox.y, `${width}px: panels below the photo`).toBeGreaterThanOrEqual(photoBox.y + photoBox.height)
      expect(panelsBox.x, `${width}px: panels under the photo, not beside it`).toBeLessThan(photoBox.x + photoBox.width)
    }
  }

  // Without a remix the photo's place holds Create first remix, which gets
  // the same width.
  for (const id of remixIds.splice(0)) await page.request.delete(`/api/admin/remixes/${id}`)
  await page.reload()
  const create = page.getByRole('button', { name: 'Create first remix', exact: true })
  await expect(create).toBeVisible()
  expect(await lineCount(create), 'Create first remix lines').toBe(1)

  // The panels have nothing to show yet, so they are left out and the message
  // is centred on the whole editor.
  await expect(remixes).toBeHidden()
  await resizeViewport(page, { width: 1280, height: 900 })
  const editor = (await surface.boundingBox())!
  const button = (await create.boundingBox())!
  expect(Math.abs(button.x + button.width / 2 - (editor.x + editor.width / 2)), 'Create first remix centred').toBeLessThan(2)
})
