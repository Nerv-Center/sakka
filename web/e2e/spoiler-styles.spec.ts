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
  for (let attempt = 0; attempt < 3; attempt++) {
    await fetch(`${API}/spaces/example/general/posts/${slug}`, { method: 'DELETE', headers }).catch(() => {})
    await new Promise(r => setTimeout(r, 200 * (attempt + 1)))
    const res = await fetch(`${API}/spaces/example/general/posts`, {
      method: 'POST',
      headers,
      body: JSON.stringify({ title, slug, body, draft: false }),
    })
    if (res.ok) return
    if (attempt === 2) throw new Error(`createPost(${slug}) failed: ${res.status}`)
  }
}

async function deletePost(slug: string) {
  await fetch(`${API}/spaces/example/general/posts/${slug}`, {
    method: 'DELETE',
    headers: { Authorization: `Bearer ${adminToken()}` },
  }).catch(() => {})
}

test.describe.serial('Spoiler styles in editor preview', () => {
  const SLUG = 'spoiler-preview-test'
  const body = `#import "sakka.typ": spoiler

Text before #spoiler(style: "redacted")[secret text] text after.

#spoiler[Blur content here.]
`

  test.beforeAll(async () => { await createPost(SLUG, 'Spoiler Preview Test', body) })
  test.afterAll(async () => { await deletePost(SLUG) })

  test('redacted spoiler renders in preview as inline span', async ({ page }) => {
    await page.goto(`/_kanri/editor/example/general/${SLUG}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open preview
    await page.locator('button[title*="preview" i]').first().click()

    // Wait for preview compilation
    await page.waitForTimeout(3_000)

    // The preview uses shadow DOM — evaluate inside it
    const result = await page.evaluate(() => {
      // Find any element with an open shadow root
      const hosts = Array.from(document.querySelectorAll('*')).filter(el => el.shadowRoot)
      for (const host of hosts) {
        const shadow = host.shadowRoot
        if (shadow) {
          const el = shadow.querySelector('.sp-redacted')
          if (el) {
            return {
              found: true,
              tagName: el.tagName.toLowerCase(),
              hasInnerText: !!el.querySelector('.sp-redacted-text'),
              isRevealed: el.classList.contains('revealed'),
            }
          }
        }
      }
      return { found: false, tagName: '', hasInnerText: false, isRevealed: false }
    })

    expect(result.found).toBe(true)
    expect(result.tagName).toBe('span')
    expect(result.hasInnerText).toBe(true)
    expect(result.isRevealed).toBe(false)
  })

  test('block spoiler renders in preview with checkbox toggle', async ({ page }) => {
    await page.goto(`/_kanri/editor/example/general/${SLUG}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open preview
    await page.locator('button[title*="preview" i]').first().click()
    await page.waitForTimeout(3_000)

    // The preview uses shadow DOM — evaluate inside it
    const hasSpoiler = await page.evaluate(() => {
      // Find any element with an open shadow root
      const hosts = Array.from(document.querySelectorAll('*')).filter(el => el.shadowRoot)
      for (const host of hosts) {
        const shadow = host.shadowRoot
        if (shadow) {
          const el = shadow.querySelector('.sakka-spoiler')
          if (el) {
            const toggle = el.querySelector('.sp-toggle')
            const btn = el.querySelector('.sp-btn')
            return { found: true, hasToggle: !!toggle, hasBtn: !!btn }
          }
        }
      }
      return { found: false, hasToggle: false, hasBtn: false }
    })

    expect(hasSpoiler.found).toBe(true)
    expect(hasSpoiler.hasToggle).toBe(true)
    expect(hasSpoiler.hasBtn).toBe(true)
  })

  test('SVG pixelate filters are injected into preview shadow DOM', async ({ page }) => {
    // Regression: mosaic/censored spoiler styles use url(#sp-pixelate) which
    // references SVG filter elements that only existed in base.html — not in
    // the editor preview's shadow DOM. Filters silently did nothing.
    await page.goto(`/_kanri/editor/example/general/${SLUG}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await page.locator('button[title*="preview" i]').first().click()
    await page.waitForTimeout(3_000)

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

test.describe.serial('Block drag-to-reorder', () => {
  const SLUG = 'block-drag-test'
  const body = `#import "sakka.typ": spoiler

= First Section

Paragraph under first.

= Second Section

Paragraph under second.
`

  test.beforeAll(async () => { await createPost(SLUG, 'Block Drag Test', body) })
  test.afterAll(async () => { await deletePost(SLUG) })

  test('preview injects data-src-block attributes on block elements', async ({ page }) => {
    await page.goto(`/_kanri/editor/example/general/${SLUG}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open preview
    await page.locator('button[title*="preview" i]').first().click()
    await page.waitForTimeout(3_000)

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

    // Open preview
    await page.locator('button[title*="preview" i]').first().click()
    await page.waitForTimeout(3_000)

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

test.describe('Preview mode buttons', () => {
  test('pan and block mode buttons exist and toggle', async ({ page }) => {
    // UI behavior test — mode toggles are session-only, not persisted
    // Regression: preview modes renamed hand→pan, edit→block.
    // Verify the buttons exist with correct titles and toggle correctly.
    await page.goto(`/_kanri/editor/example/general/traits`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Open split preview
    await page.locator('button[title*="preview" i]').first().click()
    await page.waitForTimeout(1_000)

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
