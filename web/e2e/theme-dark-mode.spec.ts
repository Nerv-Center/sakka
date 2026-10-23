import { test, expect, type Page } from './fixtures'

// A colour override saved in light mode must not leak into dark mode on the
// public site. A page is dark when the reader saved the dark toggle
// (localStorage `theme`, applied as <html data-theme>) or, with nothing saved,
// when the OS prefers dark.

const THEME = 'vanilla-base'
const LIGHT_ACCENT = '#c0ffee'
const THEME_LIGHT_ACCENT = '#2563eb'
const THEME_DARK_ACCENT = '#60a5fa'

interface Case { saved: 'light' | 'dark' | null; os: 'light' | 'dark'; expected: string }

const CASES: Case[] = [
  { saved: 'light', os: 'light', expected: LIGHT_ACCENT },
  { saved: 'light', os: 'dark', expected: LIGHT_ACCENT },
  { saved: null, os: 'light', expected: LIGHT_ACCENT },
  { saved: 'dark', os: 'light', expected: THEME_DARK_ACCENT },
  { saved: 'dark', os: 'dark', expected: THEME_DARK_ACCENT },
  { saved: null, os: 'dark', expected: THEME_DARK_ACCENT },
]

async function accentOnPublicPage(page: Page, c: Case): Promise<string> {
  await page.emulateMedia({ colorScheme: c.os })
  await page.addInitScript((saved) => {
    try {
      if (saved) localStorage.setItem('theme', saved)
      else localStorage.removeItem('theme')
    } catch { /* storage unavailable: the page falls back to the OS setting */ }
  }, c.saved)
  await page.goto('/', { waitUntil: 'load' })
  return page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--accent').trim())
}

test.describe('Theme colour overrides and dark mode', () => {
  test.afterEach(async ({ request }) => {
    const res = await request.put(`/api/themes/${THEME}/tokens?scope=default`, { data: { light: {}, dark: {} } })
    expect(res.ok()).toBe(true)
  })

  test('a light override applies in light mode only', async ({ browser, baseURL, request }) => {
    // Before the override the page shows the theme's own accent, so the
    // checks below measure the override and not a page without the theme.
    const before = await browser.newPage({ baseURL })
    expect(await accentOnPublicPage(before, { saved: 'light', os: 'light', expected: '' })).toBe(THEME_LIGHT_ACCENT)
    await before.close()

    const res = await request.put(`/api/themes/${THEME}/tokens?scope=default`, {
      data: { light: { 'color.accent': LIGHT_ACCENT }, dark: {} },
    })
    expect(res.ok()).toBe(true)

    for (const c of CASES) {
      // A fresh page per case: init scripts and saved storage don't carry over.
      const page = await browser.newPage({ baseURL })
      expect(await accentOnPublicPage(page, c), `saved ${c.saved ?? 'nothing'}, OS ${c.os}`).toBe(c.expected)
      await page.close()
    }
  })
})
