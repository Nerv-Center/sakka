import { test, expect, type Page } from './fixtures'
import { blankIcons } from './_helpers'

// A block-mode page with one block of every type and the nav-order field shown,
// so every control of the block page editor is on screen.
const BLOCKS = [
  { type: 'text', heading: 'Welcome', body: '<p>Hello</p>' },
  { type: 'image', src: 'photo.jpg', alt: 'Photo', caption: '', width: '' },
  { type: 'links', items: [{ label: 'Mail', url: 'mailto:hello@example.com', icon: '' }] },
  { type: 'spacer', size: 'md' },
  { type: 'embed', html: '' },
]
const ADD_BLOCK = ['Text', 'Image', 'Links', 'Spacer', 'Embed']

/** The colour an admin token resolves to in the current colour scheme. */
async function tokenColour(page: Page, name: string): Promise<string> {
  return page.evaluate(variable => {
    const probe = document.createElement('span')
    probe.style.color = `var(${variable})`
    document.body.append(probe)
    const colour = getComputedStyle(probe).color
    probe.remove()
    return colour
  }, name)
}

for (const colorScheme of ['light', 'dark'] as const) {
  test(`block page editor is readable and fits phones in ${colorScheme}`, async ({ page }, testInfo) => {
    const slug = `e2e-contact-${colorScheme}`
    await page.request.delete(`/api/admin/pages/${slug}`).catch(() => {})
    const created = await page.request.post('/api/admin/pages', { data: { slug, title: 'Contact', template: 'blank-block' } })
    expect(created.ok()).toBe(true)
    const filled = await page.request.put(`/api/admin/pages/${slug}`, {
      data: { title: 'Contact', mode: 'block', body: BLOCKS, layout: 'default', in_nav: true, nav_order: 1 },
    })
    expect(filled.ok()).toBe(true)
    try {
      await page.emulateMedia({ colorScheme, reducedMotion: 'reduce' })
      await page.setViewportSize({ width: 1280, height: 900 })
      await page.goto(`/_kanri/admin/pages/${slug}`)
      const title = page.getByPlaceholder('Page title')
      await expect(title).toHaveValue('Contact')

      // The back link and the block and link buttons hold only an icon, so each
      // needs a name of its own.
      await expect(page.getByRole('link', { name: 'Back to pages', exact: true })).toHaveAttribute('href', /\/pages$/)
      for (const name of ['Move block up', 'Move block down', 'Remove block']) {
        await expect(page.getByRole('button', { name, exact: true }), name).toHaveCount(BLOCKS.length)
      }
      await expect(page.getByRole('button', { name: 'Remove link', exact: true })).toHaveCount(1)

      // Text follows the admin colour tokens, so it reads in both schemes.
      const fg = await tokenColour(page, '--admin-fg')
      const muted = await tokenColour(page, '--admin-muted')
      const settings = page.getByTestId('page-settings')
      await expect(title).toHaveCSS('color', fg)
      await expect(page.getByText(`/${slug}`, { exact: true })).toHaveCSS('color', muted)
      for (const name of ADD_BLOCK) await expect(page.getByRole('button', { name, exact: true })).toHaveCSS('color', muted)
      for (const label of ['Mode', 'Layout', 'Show in nav']) {
        await expect(settings.getByText(label, { exact: true })).toHaveCSS('color', muted)
      }

      const surface = page.locator('.kanri-surface')
      for (const width of [1280, 390, 320]) {
        await page.setViewportSize({ width, height: width < 800 ? 844 : 900 })

        // Nothing is pushed past the right edge of the screen.
        const offscreen = await surface.evaluate((root, right) =>
          [...root.querySelectorAll('*')]
            .filter(el => { const box = el.getBoundingClientRect(); return box.width > 0 && box.right > right + 1 })
            .map(el => `${el.tagName.toLowerCase()}.${[...el.classList].join('.')}`), width)
        expect(offscreen, `${width}px: elements past the right edge`).toEqual([])
        await expect(page.getByRole('button', { name: 'Save & Build', exact: true })).toBeInViewport({ ratio: 1 })

        // Every icon is drawn.
        expect(await blankIcons(page.locator('.legacy-page-editor')), `${width}px: icons with no size`).toEqual([])

        // Settings sit beside the blocks on a wide screen and below them on a
        // phone, never on top of the add-block buttons.
        const card = (await settings.boundingBox())!
        for (const name of ADD_BLOCK) {
          const box = (await page.getByRole('button', { name, exact: true }).boundingBox())!
          if (width === 1280) expect(card.x, `${name}: settings beside`).toBeGreaterThanOrEqual(box.x + box.width)
          else expect(card.y, `${name}: settings below`).toBeGreaterThanOrEqual(box.y + box.height)
        }

        if (width < 800) {
          const small = await surface.evaluate(root =>
            [...root.querySelectorAll('button:not([role="switch"]), input:not([type="radio"]), select')]
              .filter(el => { const box = el.getBoundingClientRect(); return box.width > 0 && (box.width < 44 || box.height < 44) })
              .map(el => {
                const box = el.getBoundingClientRect()
                const name = el.getAttribute('aria-label') ?? el.getAttribute('placeholder') ?? el.textContent?.trim() ?? ''
                return `${el.tagName.toLowerCase()} "${name}" ${Math.round(box.width)}x${Math.round(box.height)}`
              }))
          expect(small, `${width}px: controls smaller than 44px`).toEqual([])
          await page.screenshot({ path: testInfo.outputPath(`block-editor-${colorScheme}-${width}.png`) })
        }
      }
    } finally {
      await page.request.delete(`/api/admin/pages/${slug}`)
    }
  })
}
