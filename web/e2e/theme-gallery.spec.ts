import { mkdirSync, readFileSync, writeFileSync, rmSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { test as base, expect, workerServer, type Page } from './fixtures'
import type { ThemeInfo } from '../src/api/types'

const test = base.extend<{ createThemeDirectory: (slug: string) => string }>({
  createThemeDirectory: async ({ perWorkerServer }, use) => {
    const root = resolve(dirname(perWorkerServer.dbPath), 'themes')
    const created: string[] = []
    await use(slug => {
      const dir = resolve(root, slug)
      if (dirname(dir) !== root || !slug.startsWith('palette-test-')) {
        throw new Error('Refusing to create a theme outside fixture themes')
      }
      // An existing directory must never become owned by this test.
      mkdirSync(dir)
      created.push(dir)
      return dir
    })
    // Playwright runs fixture teardown separately, preserving test failures.
    for (const dir of created) {
      if (dirname(dir) !== root) throw new Error('Refusing cleanup outside fixture themes')
      rmSync(dir, { recursive: true, force: true })
    }
  },
})

test.describe.configure({ mode: 'serial' })

function card(page: Page, slug: string) {
  return page.locator('.theme-card').filter({ has: page.locator('.theme-name', { hasText: new RegExp(`^${slug}$`) }) })
}

async function observeAssets(page: Page) {
  const requests: { path: string; type: string }[] = []
  const prohibited: string[] = []
  const origin = new URL(workerServer().baseURL).origin
  // Abort every theme/remote asset attempt so a regression cannot contact it.
  await page.route('**/*', async route => {
    const request = route.request()
    const url = new URL(request.url())
    requests.push({ path: url.pathname, type: request.resourceType() })
    if (url.origin !== origin || /\/static\/themes\/|\/api\/theme-tokens\.css|\/api\/themes\/[^/]+\//.test(url.pathname)) {
      prohibited.push(url.toString())
      await route.abort()
    } else { await route.continue() }
  })
  return { requests, prohibited }
}

test('four real palettes, shared search and responsive admin themes', async ({ page, request }) => {
  const audit = await observeAssets(page)
  const response = await request.get('/api/themes')
  expect(response.ok()).toBe(true)
  const themes = await response.json() as ThemeInfo[]
  expect(themes).toHaveLength(4)
  expect(themes.every(t => t.palette)).toBe(true)
  await page.goto('/_kanri/admin/themes')
  await expect(page.locator('.theme-thumbnail[data-state="ready"]')).toHaveCount(4)
  for (const theme of themes) {
    const p = theme.palette!
    await expect(card(page, theme.slug).locator('.theme-thumbnail')).toHaveCSS('background-color', `rgb(${p.paper.r}, ${p.paper.g}, ${p.paper.b})`)
    await expect(card(page, theme.slug).locator('.eyebrow')).toHaveCSS('background-color', `rgb(${p.accent.r}, ${p.accent.g}, ${p.accent.b})`)
  }
  const search = page.getByRole('textbox', { name: 'Search themes...' })
  await search.fill(' TERminal ')
  await expect(page.locator('.theme-card')).toHaveCount(1)
  await search.fill('no-such-theme')
  await expect(page.getByText('No themes matching "no-such-theme"')).toBeVisible()
  await search.fill('')
  for (const mode of ['dark', 'light']) {
    // The rail holds the theme button; phone widths replace the rail with the menu.
    await page.setViewportSize({ width: 1440, height: 1000 })
    for (let attempt = 0; attempt < 3 && await page.locator('html').getAttribute('data-admin-theme') !== mode; attempt++) {
      await page.getByTestId('kanri-rail-theme').click()
    }
    await expect(page.locator('html')).toHaveAttribute('data-admin-theme', mode)
    for (const width of [1440, 940, 390, 320]) {
      await page.setViewportSize({ width, height: 1000 })
      await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
      await card(page, 'terminal').scrollIntoViewIfNeeded()
      const bounds = await card(page, 'terminal').locator('.theme-thumbnail').boundingBox()
      const outer = await card(page, 'terminal').boundingBox()
      expect(bounds!.width).toBeLessThanOrEqual(outer!.width)
      expect(bounds!.height).toBe(184)
      if (width === 1440 || width === 390) {
        await page.screenshot({ path: test.info().outputPath(`themes-${mode}-${width}.png`), fullPage: true, animations: 'disabled' })
      }
    }
  }
  expect(page.frames()).toHaveLength(1)
  expect(audit.prohibited).toEqual([])
  writeFileSync(test.info().outputPath('four-theme-network.json'), JSON.stringify(audit, null, 2))
  await test.info().attach('four-theme-network', { body: JSON.stringify(audit, null, 2), contentType: 'application/json' })
})

test('saved default overrides appear without a site build and cards still navigate', async ({ page, request }) => {
  const saved = await request.put('/api/themes/terminal/tokens?scope=default', { data: { light: { 'color.accent': '#ffb000' }, dark: {} } })
  expect(saved.ok()).toBe(true)
  await page.goto('/_kanri/admin/themes')
  await expect(card(page, 'terminal').locator('.eyebrow')).toHaveCSS('background-color', 'rgb(255, 176, 0)')
  await card(page, 'terminal').locator('.theme-name').click()
  await expect(page).toHaveURL(/themes\/terminal$/)
  expect((await request.put('/api/themes/terminal/tokens?scope=default', { data: { light: {}, dark: {} } })).ok()).toBe(true)
})

test('128 installed themes use one listing and no theme assets even after scrolling', async ({ page, request, createThemeDirectory }) => {
  const root = resolve(dirname(workerServer().dbPath), 'themes')
  const base = JSON.parse(readFileSync(join(root, 'vanilla-base/tokens.json'), 'utf8'))
  for (let i = 0; i < 124; i++) {
    const slug = `palette-test-${String(i).padStart(3, '0')}`
    const dir = createThemeDirectory(slug)
    mkdirSync(join(dir, 'static'), { recursive: true })
    writeFileSync(join(dir, 'theme.toml'), `name = "Palette test ${i}"\ninherits = "vanilla-base"\n`)
    const colors = structuredClone(base.color)
    colors.accent.$value = `#${i.toString(16).padStart(2, '0')}80c0`
    writeFileSync(join(dir, 'tokens.json'), JSON.stringify({ color: colors }))
    writeFileSync(join(dir, 'base.html'), '<script src="https://example.invalid/theme.js"></script>')
    writeFileSync(join(dir, 'static/style.css'), '@import "https://example.invalid/theme.css"; @font-face {font-family:Probe;src:url(https://example.invalid/font.woff2)} body{background:url(https://example.invalid/image.png);font-family:Probe}')
    writeFileSync(join(dir, 'static/theme.js'), 'throw new Error("Theme script must never run")')
  }
  const response = await request.get('/api/themes')
  const body = await response.body()
  const themes = JSON.parse(body.toString()) as ThemeInfo[]
  expect(response.ok()).toBe(true)
  expect(themes).toHaveLength(128)
  expect(themes.every(theme => theme.palette)).toBe(true)
  const audit = await observeAssets(page)
  const errors: string[] = []
  page.on('pageerror', error => errors.push(error.message))
  await page.setViewportSize({ width: 1440, height: 1000 })
  await page.goto('/_kanri/admin/themes')
  await expect(page.locator('.theme-thumbnail[data-state="ready"]')).toHaveCount(128)
  for (let i = 0; i < 124; i += 8) await card(page, `palette-test-${String(i).padStart(3, '0')}`).scrollIntoViewIfNeeded()
  await card(page, 'vanilla-base').scrollIntoViewIfNeeded()
  const search = page.getByRole('textbox', { name: 'Search themes...' })
  await search.fill('palette-test-123')
  await expect(page.locator('.theme-card')).toHaveCount(1)
  await expect(page.locator('.eyebrow')).toHaveCSS('background-color', 'rgb(123, 128, 192)')
  await search.fill('')
  await expect(page.locator('.theme-card')).toHaveCount(128)
  await card(page, 'codex').scrollIntoViewIfNeeded()
  await page.screenshot({ path: test.info().outputPath('themes-128.png'), animations: 'disabled' })
  const counts = await page.evaluate(() => ({
    thumbnails: document.querySelectorAll('.theme-thumbnail').length,
    nodes: document.querySelectorAll('.theme-thumbnail *').length,
    embeddedResources: document.querySelectorAll('.theme-thumbnail iframe,.theme-thumbnail link,.theme-thumbnail img,.theme-thumbnail script,.theme-thumbnail style,.theme-thumbnail object').length,
  }))
  expect(counts.embeddedResources).toBe(0)
  expect(page.frames()).toHaveLength(1)
  expect(audit.prohibited).toEqual([])
  expect(audit.requests.filter(r => r.path === '/api/themes')).toHaveLength(1)
  expect(errors).toEqual([])
  const evidence = { themes: themes.length, listingBytes: body.length, frameCount: page.frames().length, ...counts, errors, ...audit }
  writeFileSync(test.info().outputPath('128-theme-evidence.json'), JSON.stringify(evidence, null, 2))
  await test.info().attach('128-theme-evidence', { body: JSON.stringify(evidence, null, 2), contentType: 'application/json' })
  console.log(JSON.stringify({ themes: 128, listingBytes: body.length, thumbnailNodes: counts.nodes, themeAssetRequests: audit.prohibited.length }))
  // Positive control: prove the request guard detects an attempted theme asset.
  await page.evaluate(() => { const img = document.createElement('img'); img.src = '/static/themes/palette-test-000/probe.png'; document.body.append(img) })
  await expect.poll(() => audit.prohibited.length).toBe(1)
})

test('creation and import return validated palettes immediately', async ({ request }) => {
  const created = await request.post('/api/themes', { data: { name: 'Palette created', from: 'terminal' } })
  expect(created.ok()).toBe(true)
  const theme = await created.json() as ThemeInfo
  expect(theme.palette?.accent).toEqual({ r: 127, g: 220, b: 138, a: 1 })
  try {
    const exported = await request.post('/api/themes/palette-created/export')
    expect(exported.ok()).toBe(true)
    const imported = await request.post('/api/themes/import', { multipart: {
      file: { name: 'palette-imported.zip', mimeType: 'application/zip', buffer: await exported.body() },
    } })
    expect(imported.ok()).toBe(true)
    expect((await imported.json() as ThemeInfo).palette).toEqual(theme.palette)
  } finally {
    await request.delete('/api/themes/palette-imported')
    await request.delete('/api/themes/palette-created')
  }
})

test('invalid metadata is an unavailable palette, and loading and API errors stay usable', async ({ page, request, createThemeDirectory }) => {
  const dir = createThemeDirectory('palette-test-invalid')
  writeFileSync(join(dir, 'theme.toml'), 'name="Invalid palette"\ntokens="../vanilla-base/tokens.json"\n')
  const response = await request.get('/api/themes')
  const themes = await response.json() as ThemeInfo[]
  expect(themes.find(t => t.slug === 'palette-test-invalid')?.palette).toBeNull()
  await page.goto('/_kanri/admin/themes')
  await expect(card(page, 'palette-test-invalid').getByText('Colors unavailable')).toBeVisible()
  await expect(page.locator('.theme-thumbnail[data-state="ready"]')).toHaveCount(4)
  let release!: () => void
  const gate = new Promise<void>(resolve => { release = resolve })
  await page.route('**/api/themes', async route => { await gate; await route.fulfill({ status: 500, json: { error: 'Theme listing unavailable' } }) })
  await page.reload()
  await expect(page.getByText('Loading themes...')).toBeVisible()
  release()
  await expect(page.getByText(/Theme listing unavailable/)).toBeVisible()
  await test.info().attach('unavailable-palette-response', { body: JSON.stringify(themes.find(t => t.slug === 'palette-test-invalid')), contentType: 'application/json' })
})

test('a card opens its theme from anywhere outside its footer links and buttons', async ({ page }) => {
  await page.goto('/_kanri/admin/themes')
  const defaultCard = page.locator('.theme-card-default')
  const slug = (await defaultCard.locator('.theme-name').textContent())!.trim()
  const opened = new RegExp(`/admin/themes/${slug}$`)
  await defaultCard.locator('.theme-footer').scrollIntoViewIfNeeded()
  const usage = (await defaultCard.locator('.theme-usage').boundingBox())!
  const actions = (await defaultCard.locator('.theme-actions').boundingBox())!
  const footer = (await defaultCard.locator('.theme-footer').boundingBox())!

  // The footer's empty space and its spaces label open the theme.
  await page.mouse.click((usage.x + usage.width + actions.x) / 2, footer.y + footer.height / 2)
  await expect(page).toHaveURL(opened)
  await page.goBack()
  // A click on the label lands on the card's link, which covers it.
  await defaultCard.locator('.theme-footer').scrollIntoViewIfNeeded()
  const spaces = (await defaultCard.locator('.theme-spaces').boundingBox())!
  await page.mouse.click(spaces.x + spaces.width / 2, spaces.y + spaces.height / 2)
  await expect(page).toHaveURL(opened)
  await page.goBack()
  // So does the gap between two action buttons.
  await defaultCard.locator('.theme-footer').scrollIntoViewIfNeeded()
  const buttons = defaultCard.locator('.action-btn')
  const first = (await buttons.nth(0).boundingBox())!
  const second = (await buttons.nth(1).boundingBox())!
  await page.mouse.click((first.x + first.width + second.x) / 2, first.y + first.height / 2)
  await expect(page).toHaveURL(opened)
  await page.goBack()

  // The footer's own link and buttons keep their actions.
  await defaultCard.getByTitle('Assign theme').click()
  await expect(page.getByRole('dialog')).toBeVisible()
  await expect(page).toHaveURL(/\/admin\/themes$/)
  await page.keyboard.press('Escape')
  await defaultCard.locator('.theme-site-default').click()
  await expect(page).toHaveURL(/\/admin\/settings\/appearance$/)
})
