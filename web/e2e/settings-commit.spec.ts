import { test, expect, type Page } from './fixtures'
import { writeFile } from 'node:fs/promises'

const row = (page: Page, key: string) => page.locator(`[data-setting-id="${key}"]`)
const endpoint = '**/api/settings/instance'

test.describe('Settings commit behavior', () => {
  let instanceBefore: Record<string, unknown>
  let spaceBefore: unknown
  let userBefore: Record<string, unknown>
  test.beforeEach(async ({ request }) => {
    const instance = await (await request.get('/api/settings/instance')).json()
    const keys = ['site.title', 'base_url', 'site.default_visibility', 'media.convert.webp', 'media.convert.quality', 'security.mac_config', 'header.show_title', 'security.crowdsec_url']
    instanceBefore = Object.fromEntries(keys.map(key => [key, instance.values[key]]))
    // An absent policy means application defaults. Undefined is omitted from
    // JSON, so explicitly restore the empty policy after the WAN-toggle test.
    instanceBefore['security.mac_config'] ??= '{}'
    spaceBefore = (await (await request.get('/api/settings/space/example')).json()).values.default_visibility ?? null
    const user = (await (await request.get('/api/settings/user')).json()).values
    userBefore = { 'word-wrap': user['word-wrap'] ?? '0' }
  })
  test.afterEach(async ({ request }) => {
    for (const response of await Promise.all([
      request.patch('/api/settings/instance', { data: instanceBefore }),
      request.patch('/api/settings/space/example', { data: { default_visibility: spaceBefore } }),
      request.patch('/api/settings/user', { data: userBefore }),
    ])) expect(response.ok(), `${response.url()}: ${response.status()} ${await response.text()}`).toBe(true)
  })

  test('a slider drag writes once on release', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/media')
    const field = row(page, 'media.convert.quality')
    const slider = field.locator('input[type="range"]')
    const writes: Record<string, unknown>[] = []
    page.on('request', request => {
      if (request.method() === 'PATCH' && request.url().endsWith('/api/settings/instance')) writes.push(request.postDataJSON())
    })
    const initial = Number(await slider.inputValue())
    await slider.scrollIntoViewIfNeeded()
    const bounds = (await slider.boundingBox())!
    await page.mouse.move(bounds.x + bounds.width * (initial - 50) / 50, bounds.y + bounds.height / 2)
    await page.mouse.down()
    await page.mouse.move(bounds.x + bounds.width * 0.5, bounds.y + bounds.height / 2, { steps: 6 })
    await page.mouse.move(bounds.x + bounds.width * 0.9, bounds.y + bounds.height / 2, { steps: 6 })
    expect(writes).toHaveLength(0)
    const final = Number(await slider.inputValue())
    expect(final).not.toBe(initial)
    await page.mouse.up()
    await expect.poll(() => writes.length).toBe(1)
    expect(writes[0]).toEqual({ 'media.convert.quality': final })
    await expect(field).toHaveAttribute('data-state', 'idle')
    await page.reload()
    await expect(slider).toHaveValue(String(final))
  })

  test('branding and integration rows persist independent fields', async ({ page }) => {
    const writes: unknown[] = []
    page.on('request', request => {
      if (request.method() === 'PATCH' && request.url().endsWith('/api/settings/instance')) writes.push(request.postDataJSON())
    })
    await page.goto('/_kanri/admin/settings/branding')
    const branding = row(page, 'header.show_title')
    const toggle = branding.getByRole('switch')
    const initial = await toggle.isChecked()
    await toggle.click()
    await expect(branding).toHaveAttribute('data-state', 'idle')
    await page.reload()
    await expect(toggle).toBeChecked({ checked: !initial })
    await page.goto('/_kanri/admin/settings/integrations')
    const integration = row(page, 'security.crowdsec_url')
    await integration.getByRole('textbox').fill('https://crowdsec.example.test')
    await integration.getByRole('textbox').press('Enter')
    await expect(integration).toHaveAttribute('data-state', 'saved')
    await page.reload()
    await expect(integration.getByRole('textbox')).toHaveValue('https://crowdsec.example.test')
    expect(writes).toEqual([{ 'header.show_title': !initial }, { 'security.crowdsec_url': 'https://crowdsec.example.test' }])
  })

  test('Escape in an open colour picker closes the picker and stays out of the settings row', async ({ page }) => {
    await page.goto('/_kanri/s/example/customize')
    const field = row(page, 'accent_color')
    const swatch = field.getByRole('button', { name: 'Base color swatch' })
    const picker = field.locator('[data-color-picker]:popover-open')
    // Counts the Escape keys that reach the row, where SettingRow cancels an override.
    await field.evaluate(el => {
      const counted = el as HTMLElement & { escapes?: number }
      counted.escapes = 0
      el.addEventListener('keydown', event => { if ((event as KeyboardEvent).key === 'Escape') counted.escapes!++ })
    })
    const escapes = () => field.evaluate(el => (el as HTMLElement & { escapes?: number }).escapes)
    await swatch.click()
    await expect(picker).toBeVisible()
    // Focus stays on the swatch: dragging in vue-color's areas does not move it either.
    await expect(swatch).toBeFocused()
    await page.keyboard.press('Escape')
    await expect(picker).toHaveCount(0)
    await expect(swatch).toBeFocused()
    expect(await escapes()).toBe(0)
    // Closed, Escape is the row's again. The input learns of the close from the
    // toggle event, which also sets aria-expanded.
    await expect(swatch).toHaveAttribute('aria-expanded', 'false')
    await page.keyboard.press('Escape')
    expect(await escapes()).toBe(1)
  })

  test('space overrides reset to the current inherited default', async ({ page, request }) => {
    expect((await request.patch('/api/settings/instance', { data: { 'site.default_visibility': 'unlisted' } })).ok()).toBe(true)
    expect((await request.patch('/api/settings/space/example', { data: { default_visibility: null } })).ok()).toBe(true)
    await page.goto('/_kanri/s/example/settings')
    const field = row(page, 'default_visibility')
    await expect(field.locator('[data-badge="inherit"]')).toHaveText('Inherited')
    await field.getByRole('button', { name: 'Override', exact: true }).click()
    // Nothing is saved until a value is picked.
    await expect(field.locator('[data-badge="inherit"]')).toHaveText('Inherited')
    await field.getByRole('radio', { name: 'Public', exact: true }).click()
    await expect(field).toHaveAttribute('data-state', 'idle')
    await expect(field.locator('[data-badge="inherit"]')).toHaveText('Overridden')
    await page.reload()
    await expect(field.getByRole('radio', { name: 'Public', exact: true })).toHaveAttribute('aria-checked', 'true')
    await field.getByRole('button', { name: 'Reset to inherited', exact: true }).click()
    await expect(field).toHaveAttribute('data-state', 'idle')
    await page.reload()
    await expect(field.locator('[data-badge="inherit"]')).toHaveText('Inherited')
    await expect(field.getByRole('radio', { name: 'Unlisted', exact: true })).toHaveAttribute('aria-checked', 'true')
    const scoped = await (await request.get('/api/settings/space/example')).json()
    expect(scoped.values.default_visibility).toBeUndefined()
  })

  test('editor preference failure reverts the control and retry persists', async ({ page }) => {
    await page.goto('/_kanri/settings/editor')
    await page.getByTestId('shell-rail-item-editor').click()
    const field = row(page, 'word-wrap')
    const toggle = field.getByRole('switch')
    const initial = await toggle.isChecked()
    let fail = true
    const writes: Record<string, unknown>[] = []
    await page.route('**/api/settings/user', route => {
      if (route.request().method() !== 'PATCH') return route.continue()
      writes.push(route.request().postDataJSON())
      if (fail) return route.fulfill({ status: 503, contentType: 'application/json', body: '{"error":"Unavailable"}' })
      return route.continue()
    })
    await toggle.click()
    await expect(field).toHaveAttribute('data-state', 'error')
    await expect(toggle).toBeChecked({ checked: initial })
    fail = false
    await field.getByRole('button', { name: 'Retry', exact: true }).click()
    await expect(field).toHaveAttribute('data-state', 'idle')
    expect(writes.map(write => Object.keys(write))).toEqual([['word-wrap'], ['word-wrap']])
    await page.reload()
    await page.getByTestId('shell-rail-item-editor').click()
    await expect(toggle).toBeChecked({ checked: !initial })
  })

  test('profile display name saves on Enter and survives reload', async ({ page, request }) => {
    await page.goto('/_kanri/profile')
    const input = row(page, 'display_name').getByRole('textbox')
    const original = await input.inputValue()
    await input.fill('Settings test editor')
    const saved = page.waitForResponse(response => response.request().method() === 'PATCH' && response.url().includes('/profile'))
    await input.press('Enter')
    expect((await saved).ok()).toBe(true)
    await page.reload()
    await expect(input).toHaveValue('Settings test editor')
    expect((await request.patch('/api/profile', { data: { display_name: original } })).ok()).toBe(true)
  })

  test('text saves on Enter and blur; Escape discards a draft; Undo persists', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/identity')
    const field = row(page, 'site.title')
    const input = field.getByRole('textbox')
    const original = await input.inputValue()
    const patches: unknown[] = []
    page.on('request', request => {
      if (request.method() === 'PATCH' && request.url().endsWith('/api/settings/instance')) patches.push(request.postDataJSON())
    })
    await input.fill('Discard this draft')
    await input.press('Escape')
    await expect(input).toHaveValue(original)
    expect(patches).toEqual([])
    await input.fill('Enter saved title')
    await input.press('Enter')
    await expect(field).toHaveAttribute('data-state', 'saved')
    expect(patches).toEqual([{ 'site.title': 'Enter saved title' }])
    await field.getByRole('button', { name: 'Undo', exact: true }).click()
    await expect(input).toHaveValue(original)
    await expect.poll(() => patches.length).toBe(2)
    await input.fill('Blur saved title')
    await row(page, 'site.description').getByRole('textbox').focus()
    await expect(field).toHaveAttribute('data-state', 'saved')
    await page.reload()
    await expect(input).toHaveValue('Blur saved title')
  })

  test('failed text keeps its draft; Retry writes only that field', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/identity')
    let fail = true
    const writes: unknown[] = []
    await page.route(endpoint, async route => {
      if (route.request().method() !== 'PATCH') return route.continue()
      writes.push(route.request().postDataJSON())
      if (fail) return route.fulfill({ status: 503, contentType: 'application/json', body: JSON.stringify({ error: 'Test save unavailable' }) })
      return route.continue()
    })
    const field = row(page, 'site.title')
    await field.getByRole('textbox').fill('Retry this title')
    await field.getByRole('textbox').press('Enter')
    await expect(field).toHaveAttribute('data-state', 'error')
    await expect(field.getByRole('textbox')).toHaveValue('Retry this title')
    fail = false
    await field.getByRole('button', { name: 'Retry', exact: true }).click()
    await expect(field).toHaveAttribute('data-state', 'saved')
    expect(writes).toEqual([{ 'site.title': 'Retry this title' }, { 'site.title': 'Retry this title' }])
    await page.reload()
    await expect(field.getByRole('textbox')).toHaveValue('Retry this title')
  })

  test('a failed toggle reverts and Retry persists the intended value', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/media')
    const field = row(page, 'media.convert.webp')
    const toggle = field.getByRole('switch')
    const initial = await toggle.isChecked()
    let fail = true
    await page.route(endpoint, route => {
      if (fail && route.request().method() === 'PATCH') return route.fulfill({ status: 503, contentType: 'application/json', body: '{"error":"Unavailable"}' })
      return route.continue()
    })
    await toggle.click()
    await expect(field).toHaveAttribute('data-state', 'error')
    await expect(toggle).toBeChecked({ checked: initial })
    fail = false
    await field.getByRole('button', { name: 'Retry', exact: true }).click()
    await expect(field).toHaveAttribute('data-state', 'idle')
    await page.reload()
    await expect(toggle).toBeChecked({ checked: !initial })
  })

  test('a pending save survives navigation without a leave prompt', async ({ page, request }) => {
    await page.goto('/_kanri/admin/settings/identity')
    let release!: () => void
    const gate = new Promise<void>(resolve => { release = resolve })
    let pending = false
    await page.route(endpoint, async route => {
      if (route.request().method() !== 'PATCH') return route.continue()
      pending = true
      await gate
      await route.continue()
    })
    await row(page, 'site.title').getByRole('textbox').fill('Saved after navigation')
    await row(page, 'site.title').getByRole('textbox').press('Enter')
    await expect.poll(() => pending).toBe(true)
    await page.getByTestId('kanri-tab-admin').click()
    await page.getByTestId('kanri-view-media-settings').click()
    await expect(page).toHaveURL(/settings\/media$/)
    release()
    await expect.poll(async () => {
      const response = await request.get('/api/settings/instance')
      return (await response.json()).values['site.title']
    }).toBe('Saved after navigation')
    await page.getByTestId('kanri-tab-customize').click()
    await expect(row(page, 'site.title').getByRole('textbox')).toHaveValue('Saved after navigation')
  })

  test('Base URL restart notice survives an unrelated save', async ({ page }) => {
    await page.goto('/_kanri/admin/settings/general')
    const url = row(page, 'base_url').getByRole('textbox')
    const original = await url.inputValue()
    await url.fill(`${original.replace(/\/$/, '')}/published`)
    await url.press('Enter')
    await expect(page.locator('.restart-notice')).toContainText('Base URL')
    await page.reload()
    await expect(page.locator('.restart-notice')).toContainText('Base URL')
    await page.getByTestId('kanri-tab-customize').click()
    await row(page, 'site.title').getByRole('textbox').fill('Unrelated title')
    await row(page, 'site.title').getByRole('textbox').press('Enter')
    await expect(row(page, 'site.title')).toHaveAttribute('data-state', 'saved')
    await expect(page.locator('.restart-notice')).toContainText('Base URL')
    await page.getByTestId('kanri-tab-admin').click()
    await url.fill(original)
    await url.press('Enter')
    await expect(row(page, 'base_url')).toHaveAttribute('data-state', 'saved')
    await expect(page.locator('.restart-notice')).toHaveCount(0)
  })

  test('saving a text row preserves its layout height', async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 900 })
    await page.goto('/_kanri/admin/settings/general')
    const field = row(page, 'base_url')
    const input = field.getByRole('textbox')
    const original = await input.inputValue()
    const before = (await field.boundingBox())!.height
    await input.fill(`${original.replace(/\/$/, '')}/layout-check`)
    await input.press('Enter')
    await expect(field).toHaveAttribute('data-state', 'saved')
    expect((await field.boundingBox())!.height).toBe(before)
  })

  test('lowering WAN protection requires confirmation before writing', async ({ page, request }) => {
    // Start with WAN denied so allowing it lowers protection and must confirm.
    const seeded = await request.patch('/api/settings/instance', { data: {
      'security.mac_config': JSON.stringify({ roles: { admin: { wan: { allowed: false, mfa: 'required' } } }, users: {} }),
    } })
    expect(seeded.ok(), `${seeded.status()}: ${await seeded.text()}`).toBe(true)
    await page.goto('/_kanri/admin/settings/security')
    const zone = page.locator('[data-role="admin"][data-zone="wan"]')
    await expect(zone).toBeAttached()
    if (!(await zone.isVisible())) await page.getByRole('main').getByRole('button', { name: /^Admin \d+\/3 networks allowed/ }).click()
    await expect(zone.getByRole('switch')).not.toBeChecked()
    const writes: unknown[] = []
    page.on('request', request => {
      if (request.method() === 'PATCH' && request.url().endsWith('/api/settings/instance')) writes.push(request.postDataJSON())
    })
    await zone.getByRole('switch').click()
    await expect(page.getByRole('dialog')).toBeVisible()
    expect(writes).toHaveLength(0)
    await page.getByRole('dialog').getByRole('button', { name: 'Cancel', exact: true }).click()
    await expect(zone.getByRole('switch')).not.toBeChecked()
    expect(writes).toHaveLength(0)
    await zone.getByRole('switch').click()
    await page.getByRole('dialog').getByRole('button', { name: 'Apply change', exact: true }).click()
    await expect.poll(() => writes.length).toBe(1)
    await expect(zone.getByRole('switch')).toBeEnabled()
    await expect(zone.getByRole('switch')).toBeChecked()
    await page.reload()
    await expect(zone).toBeAttached()
    if (!(await zone.isVisible())) await page.getByRole('main').getByRole('button', { name: /^Admin \d+\/3 networks allowed/ }).click()
    await expect(zone.getByRole('switch')).toBeChecked()
  })
})

test('all settings surfaces load without console errors or a save footer', async ({ page }, testInfo) => {
  const errors: string[] = []
  page.on('pageerror', error => errors.push(error.message))
  page.on('console', message => { if (message.type() === 'error') errors.push(message.text()) })
  const routes = [
    ...['identity', 'appearance', 'space-permissions', 'general', 'media', 'content', 'branding', 'integrations', 'git', 'security', 'bot-protection'].map(section => `/admin/settings/${section}`),
    '/s/example/settings', '/s/example/customize', '/profile', '/settings/editor', '/admin/firewall/automated',
  ]
  for (const path of routes) {
    await page.goto(`/_kanri${path}`)
    await expect(page.locator('main')).toBeVisible()
    const surface = path === '/admin/firewall/automated'
      ? page.locator('main .automated-tab')
      : page.locator('main [data-setting-id]').first()
    await expect(surface, path).toBeVisible()
    // Storage backends retain their own explicit form submission on Media.
    // The removed page footer was the source of Discard / Unsaved changes.
    await expect(page.getByRole('button', { name: 'Discard', exact: true })).toHaveCount(0)
    await expect(page.getByText('Unsaved changes', { exact: true })).toHaveCount(0)
    await expect(page.locator('main')).not.toContainText('settings.fields.')
    await page.screenshot({ path: testInfo.outputPath(`${path.replaceAll('/', '-')}.png`), fullPage: true, animations: 'disabled' })
  }
  expect(errors).toEqual([])
})

for (const section of ['general', 'media']) {
  test(`${section} controls fit narrow layouts in light and dark themes`, async ({ page }, testInfo) => {
    await page.goto(`/_kanri/admin/settings/${section}`)
    await expect(page.locator('.setting-row').first()).toBeVisible()
    for (const colorScheme of ['light', 'dark'] as const) {
      await page.emulateMedia({ colorScheme })
      for (const width of [1280, 375, 320]) {
        await page.setViewportSize({ width, height: 900 })
        await page.screenshot({ path: testInfo.outputPath(`${section}-${colorScheme}-${width}.png`), fullPage: true, animations: 'disabled' })
        expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true)
        const clipped = await page.locator('.setting-row').evaluateAll(rows => rows.flatMap(field => {
          const bounds = field.getBoundingClientRect()
          return [...field.querySelectorAll('input:not([type="hidden"]), textarea, [role="switch"], [role="radio"]')]
            .filter(control => {
              const rect = control.getBoundingClientRect()
              return rect.width > 0 && (rect.left < bounds.left - 1 || rect.right > bounds.right + 1 || rect.right > window.innerWidth + 1)
            }).map(() => field.getAttribute('data-setting-id'))
        }))
        if (clipped.length) {
          const diagnosticsPath = testInfo.outputPath('layout-diagnostics.json')
          await writeFile(diagnosticsPath, JSON.stringify(await page.locator('.shell, .shell-rail, .rail-items, .shell-content, .setting-row, .setting-row__control').evaluateAll(elements => elements.map(element => {
            const rect = element.getBoundingClientRect()
            const style = getComputedStyle(element)
            return { class: element.className, x: rect.x, width: rect.width, minWidth: style.minWidth, columns: style.gridTemplateColumns }
          }))))
          await testInfo.attach('layout-diagnostics', { contentType: 'application/json', path: diagnosticsPath })
        }
        expect(clipped, `clipped setting controls at ${width}px`).toEqual([])
        if (width <= 375) {
          const compressedLabels = await page.locator('.setting-row').evaluateAll(rows => rows.filter(field =>
            field.firstElementChild!.getBoundingClientRect().width < field.getBoundingClientRect().width - 1,
          ).map(field => field.getAttribute('data-setting-id')))
          expect(compressedLabels, 'stacked labels use the whole row width').toEqual([])
        }
      }
    }
  })
}
