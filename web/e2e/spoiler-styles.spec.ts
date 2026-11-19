import { test, expect } from './fixtures'
import { apiFetch, ensureNotesSpace, seedPost } from './_helpers'

// The Typst editor at /write/... edits notes, wiki pages and the posts the
// visual editor cannot read; blog posts open in the visual editor, so these
// specs use notes in a notes space. The bootstrap admin's session cookie comes
// from the shared storage state, so seeding through _helpers (apiFetch/seedPost)
// authenticates correctly — the editor itself reads/writes the same notes.
//
// These specs exercise the editor's live preview (PreviewPane) shadow DOM: the
// Typst body compiles via POST /api/preview and the rendered spoiler / block
// markup lands inside the preview's shadow root.

const SPACE = 'spoiler-notes-e2e'
const EDIT = (slug: string) => `/_kanri/write/${SPACE}/general/${slug}`

async function seedNote(slug: string, title: string, body?: string) {
  await ensureNotesSpace(SPACE, 'Spoiler Notes E2E')
  await seedPost(slug, title, { space: SPACE, body })
}

/** Open the split preview and wait for the compilation response. */
async function openPreview(page: import('@playwright/test').Page) {
  const resp = page.waitForResponse(r => r.url().includes('/api/preview') && r.request().method() === 'POST')
  await page.locator('button[title*="preview" i]').first().click()
  return resp
}

test.describe.serial('Spoiler styles in editor preview', { tag: '@heavy' }, () => {
  test.describe.configure({ timeout: 60_000 })
  const SLUG = 'spoiler-preview-test'
  const body = `#import "sakka.typ": spoiler

Text before #spoiler(style: "redacted")[secret text] text after.

#spoiler[Blur content here.]
`

  test.beforeAll(async () => {
    await seedNote(SLUG, 'Spoiler Preview Test', body)
  })

  test.afterAll(async () => {
    await apiFetch(`/spaces/${SPACE}/general/posts/${SLUG}`, { method: 'DELETE' }).catch(() => {})
    await apiFetch(`/trash/${SPACE}/general/${SLUG}`, { method: 'DELETE' }).catch(() => {})
  })

  test('redacted spoiler renders in preview as inline span', async ({ page }) => {
    await page.goto(EDIT(SLUG))
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    // Wait for the post body to load into the editor before opening preview
    await expect(page.locator('.cm-content')).toContainText('spoiler', { timeout: 10_000 })

    // Open preview and wait for the compilation API response
    const previewResp = openPreview(page)
    const resp = await previewResp
    expect(resp.ok(), `Preview API returned ${resp.status()}`).toBe(true)

    // Poll shadow DOM for the actual element
    await expect(async () => {
      const found = await page.evaluate(() => {
        const hosts = Array.from(document.querySelectorAll('*')).filter(el => el.shadowRoot)
        return hosts.some(h => !!h.shadowRoot?.querySelector('.sp-redacted'))
      })
      expect(found).toBe(true)
    }).toPass({ timeout: 15_000 })

    // result from toPass isn't returned — re-evaluate for assertions
    const check = await page.evaluate(() => {
      const hosts = Array.from(document.querySelectorAll('*')).filter(el => el.shadowRoot)
      for (const host of hosts) {
        const el = host.shadowRoot?.querySelector('.sp-redacted')
        if (el) return { tagName: el.tagName.toLowerCase(), hasInnerText: !!el.querySelector('.sp-redacted-text'), isRevealed: el.classList.contains('revealed') }
      }
      return { tagName: '', hasInnerText: false, isRevealed: false }
    })
    expect(check.tagName).toBe('span')
    expect(check.hasInnerText).toBe(true)
    expect(check.isRevealed).toBe(false)
  })

  test('block spoiler renders in preview with checkbox toggle', async ({ page }) => {
    await page.goto(EDIT(SLUG))
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-content')).toContainText('spoiler', { timeout: 10_000 })

    await openPreview(page)

    // Poll for .sakka-spoiler in shadow DOM
    await expect(async () => {
      const found = await page.evaluate(() => {
        const hosts = Array.from(document.querySelectorAll('*')).filter(el => el.shadowRoot)
        return hosts.some(h => h.shadowRoot?.querySelector('.sakka-spoiler'))
      })
      expect(found).toBe(true)
    }).toPass({ timeout: 15_000 })

    const hasSpoiler = await page.evaluate(() => {
      const hosts = Array.from(document.querySelectorAll('*')).filter(el => el.shadowRoot)
      for (const host of hosts) {
        const el = host.shadowRoot?.querySelector('.sakka-spoiler')
        if (el) return { hasToggle: !!el.querySelector('.sp-toggle'), hasBtn: !!el.querySelector('.sp-btn') }
      }
      return { hasToggle: false, hasBtn: false }
    })
    expect(hasSpoiler.hasToggle).toBe(true)
    expect(hasSpoiler.hasBtn).toBe(true)
  })

  test('SVG pixelate filters are injected into preview shadow DOM', async ({ page }) => {
    // Regression: mosaic/censored spoiler styles use url(#sp-pixelate) which
    // references SVG filter elements that only existed in base.html — not in
    // the editor preview's shadow DOM. Filters silently did nothing.
    await page.goto(EDIT(SLUG))
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-content')).toContainText('spoiler', { timeout: 10_000 })
    await openPreview(page)

    // Poll for SVG filters in shadow DOM
    await expect(async () => {
      const found = await page.evaluate(() => {
        const hosts = Array.from(document.querySelectorAll('*')).filter(el => el.shadowRoot)
        return hosts.some(h => h.shadowRoot?.querySelector('#sp-pixelate'))
      })
      expect(found).toBe(true)
    }).toPass({ timeout: 15_000 })

    const filters = await page.evaluate(() => {
      const hosts = Array.from(document.querySelectorAll('*')).filter(el => el.shadowRoot)
      for (const host of hosts) {
        const shadow = host.shadowRoot
        if (shadow) {
          const pixelate = shadow.querySelector('#sp-pixelate')
          const censored = shadow.querySelector('#sp-pixelate-censored')
          return {
            hasPixelate: !!pixelate,
            hasCensored: !!censored,
            pixelateTag: pixelate?.tagName.toLowerCase() ?? '',
            censoredTag: censored?.tagName.toLowerCase() ?? '',
          }
        }
      }
      return { hasPixelate: false, hasCensored: false, pixelateTag: '', censoredTag: '' }
    })

    expect(filters.hasPixelate).toBe(true)
    expect(filters.hasCensored).toBe(true)
    expect(filters.pixelateTag).toBe('filter')
    expect(filters.censoredTag).toBe('filter')
  })
})

test.describe.serial('Block drag-to-reorder', { tag: '@heavy' }, () => {
  test.describe.configure({ timeout: 60_000 })
  const SLUG = 'block-drag-test'
  const body = `#import "sakka.typ": spoiler

= First Section

Paragraph under first.

= Second Section

Paragraph under second.
`

  test.beforeAll(async () => {
    await seedNote(SLUG, 'Block Drag Test', body)
  })

  test.afterAll(async () => {
    await apiFetch(`/spaces/${SPACE}/general/posts/${SLUG}`, { method: 'DELETE' }).catch(() => {})
    await apiFetch(`/trash/${SPACE}/general/${SLUG}`, { method: 'DELETE' }).catch(() => {})
  })

  test('preview injects data-src-block attributes on block elements', async ({ page }) => {
    await page.goto(EDIT(SLUG))
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-content')).toContainText('First Section', { timeout: 10_000 })

    await openPreview(page)

    // Poll for data-src-block elements in shadow DOM
    await expect(async () => {
      const count = await page.evaluate(() => {
        const hosts = Array.from(document.querySelectorAll('*')).filter(el => el.shadowRoot)
        for (const h of hosts) {
          const n = h.shadowRoot?.querySelectorAll('[data-src-block]').length ?? 0
          if (n > 0) return n
        }
        return 0
      })
      expect(count).toBeGreaterThanOrEqual(4)
    }).toPass({ timeout: 15_000 })

    const blockCount = await page.evaluate(() => {
      const hosts = Array.from(document.querySelectorAll('*')).filter(el => el.shadowRoot)
      for (const host of hosts) {
        const shadow = host.shadowRoot
        if (shadow) {
          return shadow.querySelectorAll('[data-src-block]').length
        }
      }
      return 0
    })

    // Should have blocks: paragraph, heading, paragraph, heading, paragraph = at least 4
    expect(blockCount).toBeGreaterThanOrEqual(4)
  })

  test('block mode enables draggable attribute on block elements', async ({ page }) => {
    await page.goto(EDIT(SLUG))
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-content')).toContainText('First Section', { timeout: 10_000 })

    await openPreview(page)

    // Poll for block elements before enabling block mode
    await expect(async () => {
      const count = await page.evaluate(() => {
        const hosts = Array.from(document.querySelectorAll('*')).filter(el => el.shadowRoot)
        for (const h of hosts) {
          const n = h.shadowRoot?.querySelectorAll('[data-src-block]').length ?? 0
          if (n > 0) return n
        }
        return 0
      })
      expect(count).toBeGreaterThanOrEqual(4)
    }).toPass({ timeout: 15_000 })

    // Enable block mode — target the preview's block-mode toggle specifically
    // ("Code block" / "Math block" toolbar buttons also match title*=block).
    const blockBtn = page.getByRole('button', { name: 'Edit elements', exact: true })
    await blockBtn.first().click()
    await page.waitForTimeout(500)

    const draggableCount = await page.evaluate(() => {
      const hosts = Array.from(document.querySelectorAll('*')).filter(el => el.shadowRoot)
      for (const host of hosts) {
        const shadow = host.shadowRoot
        if (shadow) {
          return shadow.querySelectorAll('[data-src-block].block-draggable[draggable="true"]').length
        }
      }
      return 0
    })

    expect(draggableCount).toBeGreaterThanOrEqual(4)
  })
})

test.describe('Preview mode buttons', { tag: '@heavy' }, () => {
  test('pan and block mode buttons exist and toggle', async ({ page }) => {
    // UI behavior test — mode toggles are session-only, not persisted.
    // Regression: preview modes renamed hand->pan, edit->block.
    await seedNote('preview-modes', 'Preview Modes', '= Preview Modes\n\nSome text.\n')
    await page.goto(EDIT('preview-modes'))
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-content')).not.toBeEmpty({ timeout: 10_000 })

    // Open split preview
    await openPreview(page)

    // Preview actions expose distinct accessible names.
    const panBtn = page.getByRole('button', { name: 'Pan', exact: true })
    await expect(panBtn.first()).toBeVisible()

    // Block-mode button should exist (avoid the Code/Math block toolbar buttons)
    const blockBtn = page.getByRole('button', { name: 'Edit elements', exact: true })
    await expect(blockBtn.first()).toBeVisible()

    // Click Pan to activate, then click again to return to browse mode.
    await panBtn.first().click()
    await expect(panBtn).toHaveAttribute('aria-pressed', 'true')

    // Click pan again — should deactivate (toggle back to browse)
    await panBtn.first().click()
    await expect(panBtn).toHaveAttribute('aria-pressed', 'false')
  })
})
