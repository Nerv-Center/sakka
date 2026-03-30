import { test, expect } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'

const __filename = fileURLToPath(import.meta.url)
const __dirname = dirname(__filename)

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

function adminToken(): string {
  const state = JSON.parse(
    readFileSync(join(__dirname, '.auth', 'state.json'), 'utf-8'),
  )
  const origin = state.origins?.find((o: { origin: string }) => o.origin.includes('localhost'))
  const entry = origin?.localStorage?.find((e: { name: string }) => e.name === 'sakka_token')
  if (!entry) throw new Error('No sakka_token found in auth state')
  return entry.value as string
}

async function createPost(slug: string, title: string, body: string) {
  const headers = {
    'Content-Type': 'application/json',
    Authorization: `Bearer ${adminToken()}`,
  }
  // Clean both posts and trash to avoid 409 from prior failed runs
  await fetch(`${API}/spaces/example/general/posts/${slug}`, { method: 'DELETE', headers }).catch(() => {})
  await fetch(`${API}/trash/example/general/${slug}`, { method: 'DELETE', headers }).catch(() => {})
  for (let attempt = 0; attempt < 3; attempt++) {
    const res = await fetch(`${API}/spaces/example/general/posts`, {
      method: 'POST',
      headers,
      body: JSON.stringify({ title, slug, body, draft: false }),
    })
    if (res.ok || res.status === 409) return
    if (attempt < 2) await new Promise(r => setTimeout(r, 1000 * (attempt + 1)))
    else throw new Error(`createPost(${slug}) failed: ${res.status}`)
  }
}

async function deletePost(slug: string) {
  await fetch(`${API}/spaces/example/general/posts/${slug}`, {
    method: 'DELETE',
    headers: { Authorization: `Bearer ${adminToken()}` },
  }).catch(() => {})
}

test.describe.serial('Spoiler styles in editor preview', { tag: '@heavy' }, () => {
  test.describe.configure({ timeout: 60_000 })
  const SLUG = 'spoiler-preview-test'
  const body = `#import "sakka.typ": spoiler

Text before #spoiler(style: "redacted")[secret text] text after.

#spoiler[Blur content here.]
`

  // Fixture created in global-setup.ts — no beforeAll needed

  test('redacted spoiler renders in preview as inline span', async ({ page }) => {
    await page.goto(`/_kanri/editor/example/general/${SLUG}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    // Wait for the post body to load into the editor before opening preview
    await expect(page.locator('.cm-content')).toContainText('spoiler', { timeout: 10_000 })

    // Open preview and wait for the compilation API response
    const previewResp = page.waitForResponse(r => r.url().includes('/api/preview') && r.request().method() === 'POST')
    await page.locator('button[title*="preview" i]').first().click()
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
    await page.goto(`/_kanri/editor/example/general/${SLUG}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-content')).toContainText('spoiler', { timeout: 10_000 })

    const previewResp2 = page.waitForResponse(r => r.url().includes('/api/preview') && r.request().method() === 'POST')
    await page.locator('button[title*="preview" i]').first().click()
    await previewResp2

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
    await page.goto(`/_kanri/editor/example/general/${SLUG}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-content')).toContainText('spoiler', { timeout: 10_000 })
    const previewResp3 = page.waitForResponse(r => r.url().includes('/api/preview') && r.request().method() === 'POST')
    await page.locator('button[title*="preview" i]').first().click()
    await previewResp3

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

  // Fixture created in global-setup.ts — no beforeAll needed

  test('preview injects data-src-block attributes on block elements', async ({ page }) => {
    await page.goto(`/_kanri/editor/example/general/${SLUG}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-content')).toContainText('First Section', { timeout: 10_000 })

    const previewResp4 = page.waitForResponse(r => r.url().includes('/api/preview') && r.request().method() === 'POST')
    await page.locator('button[title*="preview" i]').first().click()
    await previewResp4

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
    await page.goto(`/_kanri/editor/example/general/${SLUG}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-content')).toContainText('First Section', { timeout: 10_000 })

    const previewResp5 = page.waitForResponse(r => r.url().includes('/api/preview') && r.request().method() === 'POST')
    await page.locator('button[title*="preview" i]').first().click()
    await previewResp5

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

    // Enable block mode
    const blockBtn = page.locator('button[title*="Block" i], button[title*="block" i]')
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
    // UI behavior test — mode toggles are session-only, not persisted
    // Regression: preview modes renamed hand→pan, edit→block.
    // Verify the buttons exist with correct titles and toggle correctly.
    await page.goto(`/_kanri/editor/example/general/hello-world`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-content')).not.toBeEmpty({ timeout: 10_000 })

    // Open split preview
    const previewResp6 = page.waitForResponse(r => r.url().includes('/api/preview') && r.request().method() === 'POST')
    await page.locator('button[title*="preview" i]').first().click()
    await previewResp6

    // Pan button should exist
    const panBtn = page.locator('button[title*="Pan" i], button[title*="pan" i]')
    await expect(panBtn.first()).toBeVisible()

    // Block button should exist
    const blockBtn = page.locator('button[title*="Block" i], button[title*="block" i]')
    await expect(blockBtn.first()).toBeVisible()

    // Click pan — should activate (get indigo color class)
    await panBtn.first().click()
    await expect(panBtn.first()).toHaveClass(/text-indigo/)

    // Click pan again — should deactivate (toggle back to browse)
    await panBtn.first().click()
    await expect(panBtn.first()).not.toHaveClass(/text-indigo/)
  })
})
