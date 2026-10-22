import { test, expect } from './fixtures'
import { resizeViewport } from './_helpers'

// The theme workspace (/admin/themes/:slug): the identity card and the
// Applied-to rows on a wide screen and on phones.
test('theme workspace header stacks on phones and keeps every control on screen', async ({ page }, testInfo) => {
  await page.emulateMedia({ colorScheme: 'light', reducedMotion: 'reduce' })
  await page.setViewportSize({ width: 1280, height: 900 })
  await page.goto('/_kanri/admin/themes/editorial')
  const name = page.locator('.ident-name')
  await expect(name).toContainText('editorial')
  const actions = page.locator('.ident-actions button')
  await expect(actions.first()).toBeVisible()
  const sub = page.locator('.ident-sub')
  const swatches = page.locator('.palette .sw')
  await expect(swatches.first()).toBeVisible()
  const tools = [page.getByTestId('theme-tool-components'), page.getByTestId('theme-tool-portal')]
  const edits = page.getByRole('button', { name: 'Edit', exact: true })
  await expect(edits.first()).toBeVisible()
  const surface = page.locator('.kanri-surface')

  for (const width of [1280, 390, 320]) {
    await resizeViewport(page, { width, height: 844 })
    const phone = width < 800

    // Nothing is pushed past the right edge of the screen.
    const offscreen = await surface.evaluate((root, right) =>
      [...root.querySelectorAll('*')]
        .filter(el => { const box = el.getBoundingClientRect(); return box.width > 0 && box.right > right + 1 })
        .map(el => `${el.tagName.toLowerCase()}.${[...el.classList].join('.')}`), width)
    expect(offscreen, `${width}px: elements past the right edge`).toEqual([])

    // The action buttons never cover the theme name. The name's text box is
    // measured, not its element, because squeezed text overflows its element.
    const title = await name.evaluate(el => {
      const range = document.createRange()
      range.selectNodeContents(el)
      const box = range.getBoundingClientRect()
      return { x: box.x, y: box.y, right: box.right, bottom: box.bottom }
    })
    for (const button of await actions.all()) {
      const box = (await button.boundingBox())!
      const overlaps = box.x < title.right && title.x < box.x + box.width && box.y < title.bottom && title.y < box.y + box.height
      expect(overlaps, `${width}px: action button over the theme name`).toBe(false)
      if (!phone) expect(box.x, 'actions beside the name').toBeGreaterThanOrEqual(title.right)
      if (phone) expect(Math.min(box.width, box.height), `${width}px: action button size`).toBeGreaterThanOrEqual(44)
    }

    // The details line wraps across the card, not one word per line, and the
    // palette swatches keep their size.
    expect((await sub.boundingBox())!.width, `${width}px: details line width`).toBeGreaterThan(120)
    for (const swatch of await swatches.all()) {
      expect((await swatch.boundingBox())!.width, `${width}px: swatch width`).toBeGreaterThanOrEqual(20)
    }

    for (const control of [...tools, ...await edits.all()]) {
      await control.scrollIntoViewIfNeeded()
      await expect(control).toBeInViewport({ ratio: 1 })
      if (phone) expect((await control.boundingBox())!.height, `${width}px: control height`).toBeGreaterThanOrEqual(44)
    }
    await page.screenshot({ path: testInfo.outputPath(`theme-workspace-${width}.png`) })
  }
})
