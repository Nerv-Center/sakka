import { readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import type { APIResponse } from '@playwright/test'
import { test, expect, type APIRequestContext, type Browser } from './fixtures'
import { finishBuildId } from './_build'

// The order the stylesheets of a public page apply in. The baseline holds the
// computed styles of the built-in themes; CSS_BASELINE_CAPTURE=1 writes it
// instead of comparing against it.

const BASELINE_PATH = fileURLToPath(new URL('./data/css-cascade-baseline.json', import.meta.url))
const CAPTURE = process.env.CSS_BASELINE_CAPTURE === '1'

const THEMES = ['vanilla-base', 'editorial', 'terminal', 'codex']
const MODES = ['light', 'dark'] as const
const PAGES = ['/', '/blogs/example/', '/blogs/example/general/hello-world/']
const SELECTORS = ['body', '.site-header', '.post-body', '.space-card', '.post-card']
const PROPERTIES = ['color', 'background-color', 'font-family', 'font-size', 'border-radius', 'box-shadow']

/** theme -> mode -> page -> selector -> property -> value; null when the page has no such element. */
type Baseline = Record<string, Record<string, Record<string, Record<string, Record<string, string> | null>>>>

async function finishSave(request: APIRequestContext, response: APIResponse) {
  expect(response.ok(), await response.text()).toBe(true)
  const { build_id: buildId } = await response.json() as { build_id?: string }
  expect(buildId).toBeTruthy()
  expect((await finishBuildId(request, buildId!)).status).toBe('succeeded')
}

async function computedStyles(browser: Browser, baseURL: string | undefined, mode: 'light' | 'dark', path: string) {
  const page = await browser.newPage({ baseURL })
  await page.emulateMedia({ colorScheme: mode, reducedMotion: 'reduce' })
  await page.addInitScript((saved) => {
    try { localStorage.setItem('theme', saved) } catch { /* the OS setting applies */ }
  }, mode)
  await page.goto(path, { waitUntil: 'load' })
  const styles = await page.evaluate(({ selectors, properties }) => {
    const out: Record<string, Record<string, string> | null> = {}
    for (const selector of selectors) {
      const el = document.querySelector(selector)
      if (!el) { out[selector] = null; continue }
      const style = getComputedStyle(el)
      out[selector] = Object.fromEntries(properties.map((p) => [p, style.getPropertyValue(p)]))
    }
    return out
  }, { selectors: SELECTORS, properties: PROPERTIES })
  await page.close()
  return styles
}

test.describe('Stylesheet order', () => {
  let previous = ''
  let sections: unknown[] = []
  test.beforeAll(async ({ request }) => {
    // A recent-posts section puts post cards on the home page.
    const portal = await request.get('/api/portal/config')
    expect(portal.ok(), await portal.text()).toBe(true)
    sections = (await portal.json() as { sections: unknown[] }).sections
    const put = await request.put('/api/portal/config', { data: { sections: [...sections, { type: 'posts', source: 'recent' }] } })
    expect(put.ok(), await put.text()).toBe(true)

    const response = await request.get('/api/settings/instance')
    expect(response.ok(), await response.text()).toBe(true)
    const { values } = await response.json() as { values: Record<string, unknown> }
    const value = values['site.default_theme']
    previous = typeof value === 'string' ? value : ''
  })

  test.afterAll(async ({ request }) => {
    expect((await request.put('/api/portal/config', { data: { sections } })).ok()).toBe(true)
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': previous } }))
  })

  test('built_in_themes_keep_their_computed_styles', async ({ browser, baseURL, request }) => {
    test.setTimeout(600_000)
    const actual: Baseline = {}
    for (const theme of THEMES) {
      await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': theme } }))
      actual[theme] = {}
      for (const mode of MODES) {
        actual[theme][mode] = {}
        for (const path of PAGES) {
          actual[theme][mode][path] = await computedStyles(browser, baseURL, mode, path)
        }
      }
    }
    if (CAPTURE) {
      writeFileSync(BASELINE_PATH, JSON.stringify(actual, null, 2) + '\n')
      return
    }
    const baseline = JSON.parse(readFileSync(BASELINE_PATH, 'utf8')) as Baseline
    expect(actual).toEqual(baseline)
  })
})
