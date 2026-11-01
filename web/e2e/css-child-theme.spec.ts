import { copyFileSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import type { APIResponse } from '@playwright/test'
import { test, expect, workerServer, type APIRequestContext } from './fixtures'
import { finishBuildId } from './_build'
import { deletePost, seedPost } from './_helpers'

// A child theme with its own static/style.css that inherits the base theme's
// templates. The fixture writes the theme's files directly, as a theme made
// before the base stylesheet was split has them on disk.

const THEME = 'e2e-child-sheet'
const POST = 'css-child-theme-code'

function writeThemeFile(path: string, content: string) {
  const file = join(dirname(workerServer().dbPath), 'themes', THEME, path)
  mkdirSync(dirname(file), { recursive: true })
  writeFileSync(file, content)
}

async function finishSave(request: APIRequestContext, response: APIResponse) {
  expect(response.ok(), await response.text()).toBe(true)
  const { build_id: buildId } = await response.json() as { build_id?: string }
  expect(buildId).toBeTruthy()
  expect((await finishBuildId(request, buildId!)).status).toBe('succeeded')
}

test.describe('A child theme with its own stylesheet', () => {
  let previous = ''

  test.beforeAll(async ({ request }) => {
    const settings = await request.get('/api/settings/instance')
    const value = (await settings.json() as { values: Record<string, unknown> }).values['site.default_theme']
    previous = typeof value === 'string' && value !== THEME ? value : ''
    writeThemeFile('theme.toml', 'inherits = "vanilla-base"\n')
    writeThemeFile('static/style.css', '@import url("over.css");\n.child-rule { color: rgb(1, 2, 3); }\n')
    writeThemeFile('static/over.css', ':root { --accent: #010203; }\n')
    writeThemeFile('tokens.json', JSON.stringify({
      color: { accent: { $type: 'color', $value: '#c0ffee', $extensions: { sakka: { cssVar: '--accent' } } } },
    }))
    await seedPost(POST, 'Child theme code', { body: '= Child theme code\n\n```rust\nfn main() {}\n```\n' })
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': THEME } }))
  })

  test.afterAll(async ({ request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': previous } }))
    await deletePost(POST)
    rmSync(join(dirname(workerServer().dbPath), 'themes', THEME), { recursive: true, force: true })
  })

  test('keeps the code highlighting its templates used to link', async ({ page }) => {
    await page.goto(`/blogs/example/general/${POST}/?_cb=${Date.now()}`, { waitUntil: 'load' })
    const code = page.locator('code.hljs').first()
    await expect(code).toBeAttached()
    const style = await code.evaluate((el) => {
      const s = getComputedStyle(el)
      return { display: s.display, padding: parseFloat(s.paddingLeft) }
    })
    expect(style.display).toBe('block')
    expect(style.padding).toBeGreaterThan(0)
  })

  test('has rules from the contact icon and card animation sheets', async ({ page }) => {
    await page.goto(`/?_cb=${Date.now()}`, { waitUntil: 'load' })
    const probe = await page.evaluate(() => {
      const icon = document.createElement('span')
      icon.className = 'contact-icon'
      document.body.append(icon)
      const display = getComputedStyle(icon).display
      const keyframes = [...document.styleSheets].some((sheet) => {
        const walk = (rules: CSSRuleList): boolean => [...rules].some((rule) =>
          (rule instanceof CSSKeyframesRule && rule.name === 'fx-drift')
          || ('cssRules' in rule && walk((rule as CSSGroupingRule).cssRules)))
        return walk(sheet.cssRules)
      })
      return { display, keyframes }
    })
    expect(probe.display).toBe('inline-block')
    expect(probe.keyframes).toBe(true)
  })

  test('an import with no layer loses to the theme tokens', async ({ page }) => {
    await page.goto(`/?_cb=${Date.now()}`, { waitUntil: 'load' })
    const accent = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--accent').trim())
    expect(accent).toBe('#c0ffee')
  })
})

// With its own templates, a child gets no sheet added, so its stylesheet can
// name no `theme` layer at all. Settings must still outrank theme rules.
const BARE_THEME = 'e2e-child-no-layer'

test.describe('A child theme whose stylesheet names no theme layer', () => {
  let previous = ''

  test.beforeAll(async ({ request }) => {
    const settings = await request.get('/api/settings/instance')
    const value = (await settings.json() as { values: Record<string, unknown> }).values['site.default_theme']
    previous = typeof value === 'string' && value !== BARE_THEME ? value : ''
    const themes = join(dirname(workerServer().dbPath), 'themes')
    mkdirSync(join(themes, BARE_THEME, 'static'), { recursive: true })
    writeFileSync(join(themes, BARE_THEME, 'theme.toml'), 'inherits = "vanilla-base"\n')
    writeFileSync(join(themes, BARE_THEME, 'static', 'style.css'), '/* no rules */\n')
    for (const template of ['base.html', 'post.html', 'wiki_page.html']) {
      copyFileSync(join(themes, 'vanilla-base', template), join(themes, BARE_THEME, template))
    }
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': BARE_THEME } }))
  })

  test.afterAll(async ({ request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': previous } }))
    rmSync(join(dirname(workerServer().dbPath), 'themes', BARE_THEME), { recursive: true, force: true })
  })

  test('settings still beat theme rules', async ({ page }) => {
    await page.goto(`/?_cb=${Date.now()}`, { waitUntil: 'load' })
    await page.addStyleTag({
      content: '@layer theme { .layer-probe { color: rgb(1, 1, 1); } } @layer sakka-settings { .layer-probe { color: rgb(2, 2, 2); } }',
    })
    const color = await page.evaluate(() => {
      const probe = document.createElement('span')
      probe.className = 'layer-probe'
      document.body.append(probe)
      return getComputedStyle(probe).color
    })
    expect(color).toBe('rgb(2, 2, 2)')
  })
})
