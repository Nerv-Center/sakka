import { test, expect } from './fixtures'

// The Components page + per-component editors moved under the theme workspace:
//   list   -> /admin/themes/:slug/components
//   editor -> /admin/themes/:slug/components/:name
// They use the same UiEditor shell (.activity-bar / .ui-toolbar) as before. The
// component config is theme-scoped; vanilla-base carries the built-in defaults.
const THEME = 'vanilla-base'
const COMPONENTS = `/_kanri/admin/themes/${THEME}/components`

// Live-preview editor loads compile fixtures server-side; serialize so parallel
// loads don't saturate the shared test server.
test.describe.configure({ mode: 'serial' })

test.describe('Components Page', () => {
  test('clicking component card navigates to editor', { tag: '@smoke' }, async ({ page }) => {
    await page.goto(COMPONENTS)
    await expect(page.getByRole('heading', { name: 'Components' })).toBeVisible()

    // Click the Compare card
    await page.getByRole('heading', { name: 'Compare' }).click()
    await expect(page).toHaveURL(new RegExp(`/admin/themes/${THEME}/components/compare`))
  })
})

test.describe('Compare Editor', () => {
  test('loads with group tabs', async ({ page }) => {
    await page.goto(`${COMPONENTS}/compare`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Should show Style and Labels group tabs
    await expect(page.getByRole('button', { name: 'Style' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Labels' })).toBeVisible()
  })

  test('preview iframe loads fixture', async ({ page }) => {
    await page.goto(`${COMPONENTS}/compare`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    const iframe = page.locator('iframe')
    await expect(iframe).toBeVisible()
    const src = await iframe.getAttribute('src')
    expect(src).toContain('/api/components/compare/fixture')
  })

  test('Style group shows handle controls', async ({ page }) => {
    await page.goto(`${COMPONENTS}/compare`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Style is the default group — handle controls should be visible
    await expect(page.getByText('Handle color')).toBeVisible()
    await expect(page.getByText('Handle width')).toBeVisible()
  })

  test('switching to Labels group shows label controls', async ({ page }) => {
    await page.goto(`${COMPONENTS}/compare`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Labels' }).click()
    await expect(page.getByText('Show labels')).toBeVisible()

    // Style controls should no longer be visible
    await expect(page.getByText('Handle color')).not.toBeVisible()
  })

  test('changing handle width marks as unsaved', async ({ page }) => {
    await page.goto(`${COMPONENTS}/compare`)
    await expect(page.locator('.activity-bar')).toBeVisible()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    // Drag the handle width slider
    const slider = page.locator('input[type="range"]')
    await slider.fill('5')

    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Save and verify the change persists after reload
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    await page.reload()
    await expect(page.locator('.activity-bar')).toBeVisible()
    await expect(page.locator('input[type="range"]')).toHaveValue('5')

    // Restore default
    await slider.fill('3')
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()
  })

  test('back button returns to components list', async ({ page }) => {
    await page.goto(`${COMPONENTS}/compare`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    // The shell nav also has a "Components" button — target the editor's
    // toolbar back button specifically.
    await page.getByTestId('editor-back').click()
    await expect(page).toHaveURL(new RegExp(`/admin/themes/${THEME}/components$`))
  })

})

test.describe('Spoiler Editor', () => {
  test('loads with group tabs including Label', async ({ page }) => {
    await page.goto(`${COMPONENTS}/spoiler`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await expect(page.getByRole('button', { name: 'Blur' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Box' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Mosaic' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Label' })).toBeVisible()
  })

  test('Label tab shows preset chips', async ({ page }) => {
    await page.goto(`${COMPONENTS}/spoiler`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Label' }).click()

    // All preset chips should be visible
    await expect(page.getByRole('button', { name: 'Spoiler' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'NSFW' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Content warning' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Answer' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Hidden' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Custom', exact: true })).toBeVisible()
  })

  test('Label tab shows icon picker and the fixture preview', async ({ page }) => {
    await page.goto(`${COMPONENTS}/spoiler`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Label' }).click()

    // Icon picker heading
    await expect(page.getByText('Button icon')).toBeVisible()

    // The live preview is the fixture iframe (the in-panel preview + language
    // switcher were removed; the rendered spoiler is shown in the fixture).
    const iframe = page.locator('iframe')
    await expect(iframe).toBeVisible()
    expect(await iframe.getAttribute('src')).toContain('/api/components/spoiler/fixture')
  })

  test('selecting preset marks unsaved and persists after reload', async ({ page }) => {
    await page.goto(`${COMPONENTS}/spoiler`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Label' }).click()

    // Select NSFW preset — active chips use the admin accent classes now.
    const nsfwBtn = page.getByRole('button', { name: 'NSFW', exact: true })
    await nsfwBtn.click()
    await expect(nsfwBtn).toHaveClass(/bg-admin-accent/)

    // Should show unsaved
    await expect(page.getByText('Unsaved changes')).toBeVisible()

    // Save and verify the preset persists after reload
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    await page.reload()
    await expect(page.locator('.activity-bar')).toBeVisible()
    await page.getByRole('button', { name: 'Label' }).click()
    await expect(page.getByRole('button', { name: 'NSFW', exact: true })).toHaveClass(/bg-admin-accent/)

    // Restore default (Spoiler)
    await page.getByRole('button', { name: 'Spoiler', exact: true }).click()
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()
  })

  test('i18n translations section is collapsible', async ({ page }) => {
    await page.goto(`${COMPONENTS}/spoiler`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Label' }).click()

    // Translations section starts collapsed — language inputs not visible
    await expect(page.locator('input[placeholder="English"]')).not.toBeVisible()

    // Click to expand
    await page.getByText(/Translations/).click()

    // Now language inputs should be visible
    await expect(page.locator('input[placeholder="English"]')).toBeVisible()
    await expect(page.locator('input[placeholder="日本語"]')).toBeVisible()
  })

  test('editing translation switches to Custom preset', async ({ page }) => {
    await page.goto(`${COMPONENTS}/spoiler`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Label' }).click()

    // Start with Spoiler preset selected (default)
    // Expand translations
    await page.getByText(/Translations/).click()

    // Edit the English translation
    const enInput = page.locator('input[placeholder="English"]')
    await enInput.fill('My custom label')

    // The preset should switch to Custom (indicated by active state)
    const customBtn = page.getByRole('button', { name: 'Custom', exact: true })
    await expect(customBtn).toHaveClass(/bg-admin-accent/)
  })

  test('a custom translation persists after save and reload', async ({ page }) => {
    await page.goto(`${COMPONENTS}/spoiler`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Label' }).click()
    await page.getByText(/Translations/).click()

    const label = 'E2E custom reveal'
    const enInput = page.locator('input[placeholder="English"]')
    await enInput.fill(label)
    // Editing a translation switches to the Custom preset.
    await expect(page.getByRole('button', { name: 'Custom', exact: true })).toHaveClass(/bg-admin-accent/)
    await expect(page.getByText('Unsaved changes')).toBeVisible()

    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    // Reload and confirm the custom label round-tripped through the backend.
    await page.reload()
    await expect(page.locator('.activity-bar')).toBeVisible()
    await page.getByRole('button', { name: 'Label' }).click()
    await page.getByText(/Translations/).click()
    await expect(page.locator('input[placeholder="English"]')).toHaveValue(label)

    // Restore the default preset.
    await page.getByRole('button', { name: 'Spoiler', exact: true }).click()
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()
  })

  test('fixture iframe contains sakka-spoiler wrapper', async ({ page }) => {
    await page.goto(`${COMPONENTS}/spoiler`)
    await expect(page.locator('.activity-bar')).toBeVisible()

    const iframe = page.locator('iframe')
    await expect(iframe).toBeVisible()
    const src = await iframe.getAttribute('src')
    expect(src).toContain('/api/components/spoiler/fixture')
  })
})

test.describe('Preview messages', () => {
  test('the editor updates its sandboxed preview before saving', async ({ page }) => {
    await page.goto(`${COMPONENTS}/compare`)
    await expect(page.locator('.activity-bar')).toBeVisible()
    await page.locator('input[type="range"]').fill('5')
    await expect.poll(() => page.frameLocator('iframe').locator('html').evaluate(
      el => (el as HTMLElement).style.getPropertyValue('--compare-handle-width'),
    )).toBe('5px')

    await page.goto(`${COMPONENTS}/spoiler`)
    await expect(page.locator('.activity-bar')).toBeVisible()
    const preview = page.frameLocator('iframe')
    await page.getByRole('button', { name: 'Label' }).click()
    await page.getByRole('button', { name: 'NSFW', exact: true }).click()
    await expect(preview.locator('.sp-btn-label').first()).toContainText('NSFW')
    await page.getByRole('button', { name: 'Box' }).click()
    await expect(preview.locator('.preview-section[data-mode="blur"]').first()).toBeHidden()
    await expect(preview.locator('.preview-section[data-mode="box"]').first()).toBeVisible()
  })

  test('a window opened by another site cannot change a public page', async ({ context, page, baseURL }) => {
    // Browsers ignore Cross-Origin-Opener-Policy on plain HTTP sites, and
    // `[headers] cross_origin_opener_policy = ""` removes it. Without it the
    // opener keeps a reference to the page and can post to it.
    const home = `${baseURL}/`
    await context.route(home, async route => {
      const response = await route.fetch()
      const headers = response.headers()
      delete headers['cross-origin-opener-policy']
      await route.fulfill({ response, headers })
    })
    await context.route('http://attacker.test/', route => route.fulfill({ contentType: 'text/html', body: '<!doctype html><title>Other site</title>' }))
    await page.goto('http://attacker.test/')

    const opened = context.waitForEvent('page')
    await page.evaluate(url => { (window as unknown as { opened: Window | null }).opened = window.open(url) }, home)
    const popup = await opened
    await popup.waitForLoadState('load')
    await expect.poll(() => popup.evaluate(() => [...document.scripts].some(s => s.src.includes('/components.js')))).toBe(true)

    // Messages from one window arrive in order, so the page has handled the
    // first one once the second reaches this listener.
    const handled = popup.evaluate(() => new Promise<void>(resolve => {
      window.addEventListener('message', e => { if (e.data === 'sent') resolve() })
    }))
    await page.evaluate(() => {
      const target = (window as unknown as { opened: Window }).opened
      target.postMessage({ type: 'set-css-var', name: '--from-other-site', value: 'changed' }, '*')
      target.postMessage('sent', '*')
    })
    await handled
    expect(await popup.evaluate(() => document.documentElement.style.getPropertyValue('--from-other-site'))).toBe('')
  })
})

test.describe('Shape editor', () => {
  test.afterEach(async ({ request }) => {
    await request.put(`/api/components/shape/config?theme=${THEME}`, { data: { reset: ['preset'] } })
  })

  for (const { name, choice, css } of [
    { name: 'shape', choice: 'Rounded', css: '--radius: 0.75rem;' },
  ]) {
    test(`${name}: controls, preview and a save that reaches the public CSS`, async ({ page, request }) => {
      await page.goto(`${COMPONENTS}/${name}`)
      await expect(page.getByRole('button', { name: 'Save', exact: true })).toBeVisible()

      // The preview renders the sample page, not an error.
      await expect(page.frameLocator('iframe').getByRole('button', { name: 'Subscribe' })).toBeVisible()
      await expect(page.getByTestId('component-cascade-panel')).toBeVisible()

      await page.getByRole('radio', { name: choice, exact: true }).click()
      await expect(page.getByText('Unsaved changes')).toBeVisible()
      await page.getByRole('button', { name: 'Save', exact: true }).click()
      await expect(page.getByText('Unsaved changes')).not.toBeVisible()

      await expect.poll(
        async () => (await request.get(`/static/themes/${THEME}/style.css`)).text(),
        { timeout: 30_000 },
      ).toContain(css)
    })
  }

  test('an overridden value stays readable in the inheritance list', async ({ page }) => {
    await page.goto(`${COMPONENTS}/shape`)
    await page.getByRole('radio', { name: 'Rounded', exact: true }).click()
    await page.getByRole('button', { name: 'Save', exact: true }).click()
    await expect(page.getByText('Unsaved changes')).not.toBeVisible()

    const row = page.getByTestId('component-cascade-panel').locator('.cascade-row', { hasText: 'preset' })
    await expect(row.getByRole('button', { name: 'Reset' })).toBeVisible()
    const value = row.locator('.cascade-val')
    await expect(value).toHaveText('rounded')
    // The chip and Reset button must not squeeze the value out of sight.
    const clipped = await value.evaluate(el => el.clientWidth === 0 || el.scrollWidth > el.clientWidth)
    expect(clipped, 'the value "rounded" is clipped').toBe(false)
  })
})
