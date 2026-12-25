import { test, expect } from './fixtures'

// The theme editor lives at /admin/themes/:slug/edit (the rich UiEditor with
// the activity bar). /admin/themes/:slug is the theme *detail* page.
//
// Every theme that inherits from vanilla-base — including vanilla-base itself —
// is a token theme, so the editor opens in token mode: the Colors group uses a
// scope drill-down (Site card -> hex inputs), and the Background group exposes
// the page-scope effect controls (BgEffectControls). The old file-mode-only
// surfaces (the Image background sub-controls, the auth-scope Body presets) are
// not reachable from this editor and are covered by the effect workflow instead.

// Every picker panel stays in the page; only an open one is a shown popover.
const PICKER = '[data-color-picker]:popover-open'

test.describe('Theme Editor - vanilla-base (token theme)', () => {
  // Each test loads the full editor with a live double-buffered preview, which
  // compiles HTML server-side. Run serially so concurrent editor loads don't
  // saturate the shared test server's preview pipeline (see playwright.config).
  test.describe.configure({ mode: 'serial' })

  test('Colors group shows the Site scope card', async ({ page }) => {
    await page.goto('/_kanri/admin/themes/vanilla-base/edit')
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Colors is the default group — shows the scope drill-down overview.
    const siteCard = page.locator('.color-scope-card', { hasText: 'Site' })
    await expect(siteCard).toBeVisible({ timeout: 10_000 })
  })

  test('clicking group tab switches controls', async ({ page }) => {
    await page.goto('/_kanri/admin/themes/vanilla-base/edit')
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Switch to Type group — shows the font picker (Select tab default).
    await page.getByRole('button', { name: 'Type' }).click()
    await expect(page.getByText('Font family')).toBeVisible()
    // The Colors scope cards should no longer be visible.
    await expect(page.locator('.color-scope-card')).toHaveCount(0)

    // Switch to Background group — the effect dropdown shows and the font
    // picker is gone, proving the panel swapped.
    await page.getByRole('button', { name: 'Background' }).click()
    await expect(page.getByText('Background Effect')).toBeVisible()
    await expect(page.getByText('Font family')).not.toBeVisible()
  })

  test('Decoration group shows layer panel with empty state', async ({ page }) => {
    await page.goto('/_kanri/admin/themes/vanilla-base/edit')
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Decoration' }).click()
    await expect(page.getByText('No decoration layers')).toBeVisible()
  })

  test('back button returns to the theme detail page', async ({ page }) => {
    await page.goto('/_kanri/admin/themes/vanilla-base/edit')
    await expect(page.locator('.activity-bar')).toBeVisible()

    // EditorToolbarNav back button is labelled with the theme slug.
    await page.getByRole('button', { name: 'vanilla-base' }).click()
    await expect(page).toHaveURL(/\/_kanri\/admin\/themes\/vanilla-base$/)
  })

  test('preview iframe loads a page', async ({ page }) => {
    await page.goto('/_kanri/admin/themes/vanilla-base/edit')
    await expect(page.locator('.activity-bar')).toBeVisible()

    // Double-buffered iframes: one visible, one hidden.
    const iframe = page.locator('iframe.preview-frame:not(.preview-frame-hidden)')
    await expect(iframe).toBeVisible()
  })
})

test.describe('Theme Editor - Custom theme (editable)', () => {
  // Serial for the same reason as above: these tests each spin up the live
  // preview editor, and piling them onto the shared server in parallel makes
  // preview compilation time out.
  test.describe.configure({ mode: 'serial' })

  const THEME_NAME = 'test-editable'
  const editUrl = `/_kanri/admin/themes/${THEME_NAME}/edit`

  test.beforeAll(async ({ request }) => {
    await request.post(`/api/themes`, {
      data: { name: THEME_NAME, from: 'vanilla-base' },
    })
  })

  test.afterAll(async ({ request }) => {
    await request.delete(`/api/themes/${THEME_NAME}`)
  })

  /** Open the Site colour detail and return the first swatch / hex input. */
  async function openSiteColors(page: import('@playwright/test').Page) {
    const siteCard = page.locator('.color-scope-card', { hasText: 'Site' })
    await expect(siteCard).toBeVisible({ timeout: 10_000 })
    await siteCard.click()
  }

  /**
   * Wait for the editor to settle into a clean (non-dirty) baseline. The token
   * editor briefly flashes "Unpublished changes" while it loads per-scope background
   * state (the original baseline starts empty until the scope load resolves), so
   * a freshly-opened editor can read dirty for a while under concurrent server
   * load. Reload once if the first settle window is exceeded.
   */
  async function expectCleanBaseline(page: import('@playwright/test').Page) {
    const unsaved = page.getByText('Unpublished changes')
    try {
      await expect(unsaved).not.toBeVisible({ timeout: 12_000 })
    } catch {
      // Still settling under load — a fresh load reloads the scope baseline.
      await page.reload()
      await expect(page.locator('.activity-bar')).toBeVisible()
      await expect(unsaved).not.toBeVisible({ timeout: 15_000 })
    }
  }

  test('color drill-down opens detail and picker on click', async ({ page }) => {
    await page.goto(editUrl)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await openSiteColors(page)
    // The detail view opened — its hex inputs are visible.
    await expect(page.locator('.pl-9 input[type="text"]').first()).toBeVisible()

    // Click a colour swatch to open the picker.
    const detailSwatch = page.locator('.w-7.h-7.rounded-md.border.cursor-pointer').first()
    await expect(detailSwatch).toBeVisible()
    await detailSwatch.click()
    await expect(page.locator(PICKER)).toBeVisible()
  })

  test('color picker stays open while interacting', async ({ page }) => {
    await page.goto(editUrl)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await openSiteColors(page)
    const detailSwatch = page.locator('.w-7.h-7.rounded-md.border.cursor-pointer').first()
    await expect(detailSwatch).toBeVisible()
    await detailSwatch.click()
    await expect(page.locator(PICKER)).toBeVisible()

    await page.locator(PICKER).click()
    await expect(page.locator(PICKER)).toBeVisible()
  })

  test('color picker closes on outside click', async ({ page }) => {
    await page.goto(editUrl)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await openSiteColors(page)
    const detailSwatch = page.locator('.w-7.h-7.rounded-md.border.cursor-pointer').first()
    await expect(detailSwatch).toBeVisible()
    await detailSwatch.click()
    await expect(page.locator(PICKER)).toBeVisible()

    // Click outside the picker on the toolbar (not on an iframe or picker).
    await page.locator('.ui-toolbar').click()
    await expect(page.locator(PICKER)).not.toBeVisible()
  })

  test('color picker closes on Escape and on a second press of its swatch, and moves to another swatch', async ({ page }) => {
    await page.goto(editUrl)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await openSiteColors(page)
    const swatches = page.locator('.w-7.h-7.rounded-md.border.cursor-pointer')
    await expect(swatches.first()).toBeVisible()
    await swatches.first().click()
    await expect(page.locator(PICKER)).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(page.locator(PICKER)).toHaveCount(0)
    // A press right after Escape opens it again.
    await swatches.first().click()
    await expect(page.locator(PICKER)).toBeVisible()
    await swatches.first().click()
    await expect(page.locator(PICKER)).toHaveCount(0)
    await page.waitForTimeout(300)
    await expect(page.locator(PICKER)).toHaveCount(0)

    // A press on another swatch, one the picker does not cover, moves it there:
    // 4 px below the swatch, or above it where there is no room below, left edges lined up.
    await swatches.first().click()
    const picker = page.locator(PICKER)
    const pickerBottom = (await picker.boundingBox())!.y + (await picker.boundingBox())!.height
    const tops = await swatches.evaluateAll(els => els.map(el => el.getBoundingClientRect().top))
    const other = swatches.nth(tops.findIndex(top => top > pickerBottom))
    await other.click()
    await expect(picker).toBeVisible()
    // Polled: the panel slides 4 px into place as it opens.
    await expect.poll(async () => {
      const [s, p] = [(await other.boundingBox())!, (await picker.boundingBox())!]
      const gap = p.y >= s.y ? p.y - (s.y + s.height) : s.y - (p.y + p.height)
      return { gap: Math.round(gap), left: Math.round(p.x - s.x) }
    }).toEqual({ gap: 4, left: 0 })
    await expect(picker).toHaveCSS('padding-top', '0px')
    await expect(picker).toHaveCSS('border-top-width', '0px')
    // No visible shadow: UnoCSS writes shadow-none as transparent layers.
    await expect(picker).toHaveCSS('box-shadow', /^(rgba\(0, 0, 0, 0\) 0px 0px 0px 0px(, )?)+$/)
  })

  test('color picker: a press on its swatch closes it with focus in its hex field, and Enter on another swatch moves it', async ({ page }) => {
    await page.goto(editUrl)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await openSiteColors(page)
    const swatches = page.locator('.w-7.h-7.rounded-md.border.cursor-pointer')
    const picker = page.locator(PICKER)
    await swatches.first().click()
    await expect(picker).toBeVisible()
    await picker.locator('input').first().focus()
    // Held like a person's press: the focus leaving the picker on mousedown must not close and reopen it.
    await swatches.first().click({ delay: 90 })
    await expect(picker).toHaveCount(0)
    await page.waitForTimeout(300)
    await expect(picker).toHaveCount(0)

    // The swatches are buttons: Enter on one opens the picker there, Enter on another moves it.
    await swatches.first().focus()
    await page.keyboard.press('Enter')
    await expect(picker).toBeVisible()
    await expect(swatches.first()).toHaveAttribute('aria-expanded', 'true')
    const other = swatches.last()
    await other.focus()
    await page.keyboard.press('Enter')
    await expect(picker).toBeVisible()
    await expect(other).toHaveAttribute('aria-expanded', 'true')
    await expect(swatches.first()).not.toHaveAttribute('aria-expanded', 'true')
    await expect.poll(async () => {
      const [s, p] = [(await other.boundingBox())!, (await picker.boundingBox())!]
      const gap = p.y >= s.y ? p.y - (s.y + s.height) : s.y - (p.y + p.height)
      return { gap: Math.round(gap), left: Math.round(p.x - s.x) }
    }).toEqual({ gap: 4, left: 0 })
    // Escape gives focus back to the swatch it was opened from.
    await picker.locator('input').first().focus()
    await page.keyboard.press('Escape')
    await expect(picker).toHaveCount(0)
    await expect(other).toBeFocused()
  })

  test('the base color picker opens from its swatch and Escape closes it, back on the swatch', async ({ page }) => {
    await page.goto(editUrl)
    await expect(page.locator('.activity-bar')).toBeVisible()
    await expect(page.locator('.color-scope-card', { hasText: 'Site' })).toBeVisible({ timeout: 10_000 })

    const swatch = page.getByRole('button', { name: 'Base color swatch' })
    await swatch.click()
    await expect(page.locator(PICKER)).toBeVisible()
    await expect(swatch).toHaveAttribute('aria-expanded', 'true')
    await page.locator(PICKER).click({ position: { x: 20, y: 20 } })
    await expect(page.locator(PICKER)).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(page.locator(PICKER)).toHaveCount(0)
    await expect(swatch).toBeFocused()
  })

  // The "marks as unsaved" tests assert a clean -> dirty transition, so they get
  // their own freshly-created theme. A shared theme would be loaded by several
  // tests at once under the 2-worker pool; the editor briefly reads dirty while
  // its per-scope state loads, and that flicker is unreliable to gate against
  // when many tests contend for the same theme's load endpoints.
  test('typing a hex in the Site detail marks as unsaved', async ({ page, request }) => {
    const theme = 'e2e-edit-dirty-hex'
    await request.delete(`/api/themes/${theme}`).catch(() => {})
    await request.post(`/api/themes`, { data: { name: theme, from: 'vanilla-base' } })
    try {
      await page.goto(`/_kanri/admin/themes/${theme}/edit`)
      await expect(page.locator('.activity-bar')).toBeVisible()
      await expectCleanBaseline(page)

      await openSiteColors(page)
      const hexInput = page.locator('.pl-9 input[type="text"]').first()
      await expect(hexInput).toBeVisible()
      await hexInput.clear()
      await hexInput.fill('#ff0000')
      await hexInput.press('Enter')

      await expect(page.getByText('Unpublished changes')).toBeVisible()
    } finally {
      await request.delete(`/api/themes/${theme}`).catch(() => {})
    }
  })

  test('leaving with unsaved edits asks: Stay keeps, Discard drops, Save keeps', async ({ page, request }) => {
    const theme = 'e2e-edit-leave'
    await request.delete(`/api/themes/${theme}`).catch(() => {})
    await request.post(`/api/themes`, { data: { name: theme, from: 'vanilla-base' } })
    const hexInput = page.locator('.pl-9 input[type="text"]').first()
    const prompt = page.getByRole('dialog', { name: 'Leave without saving?' })

    async function openEditor() {
      await page.goto(`/_kanri/admin/themes/${theme}/edit`)
      await expect(page.locator('.activity-bar')).toBeVisible()
      await expectCleanBaseline(page)
      await openSiteColors(page)
      await expect(hexInput).toBeVisible()
    }
    async function edit(value: string) {
      await hexInput.clear()
      await hexInput.fill(value)
      await hexInput.press('Enter')
      await expect(page.getByText('Unpublished changes')).toBeVisible()
    }
    const back = () => page.getByRole('button', { name: theme, exact: true }).click()
    const detailUrl = new RegExp(`/_kanri/admin/themes/${theme}$`)

    try {
      await openEditor()
      const original = await hexInput.inputValue()

      await edit('#aa0011')
      await back()
      await expect(prompt).toBeVisible()
      await page.getByTestId('leave-stay').click()
      await expect(prompt).not.toBeVisible()
      await expect(page).toHaveURL(/\/edit$/)
      await expect(hexInput).toHaveValue('#aa0011')

      await back()
      await page.getByTestId('leave-discard').click()
      await expect(page).toHaveURL(detailUrl)
      await openEditor()
      await expect(hexInput).toHaveValue(original)

      await edit('#aa0022')
      await back()
      await page.getByTestId('leave-save').click()
      await expect(page).toHaveURL(detailUrl)
      await openEditor()
      await expect(hexInput).toHaveValue('#aa0022')
    } finally {
      await request.delete(`/api/themes/${theme}`).catch(() => {})
    }
  })

  test('switching scope with unsaved edits asks: Stay keeps, Discard drops, a failed Save stays', async ({ page, request }) => {
    const theme = 'e2e-edit-scope-switch'
    await request.patch('/api/settings/instance', { data: { 'site.homepage_theme': '' } })
    await request.delete(`/api/themes/${theme}`).catch(() => {})
    await request.post(`/api/themes`, { data: { name: theme, from: 'vanilla-base' } })
    // The Homepage scope is offered for the theme the homepage renders with.
    expect((await request.patch('/api/settings/instance', { data: { 'site.homepage_theme': theme } })).ok()).toBe(true)
    const hexInput = page.locator('.pl-9 input[type="text"]').first()
    const prompt = page.getByRole('dialog', { name: 'Leave without saving?' })
    const scopeTrigger = page.locator('.ui-toolbar .select-trigger')
    async function edit(value: string) {
      // A scope switch reloads the controls; they take input once it ends.
      await expect(page.locator('.panel-body[aria-busy="true"]')).toHaveCount(0)
      await hexInput.clear()
      await hexInput.fill(value)
      await hexInput.press('Enter')
      await expect(page.getByText('Unpublished changes')).toBeVisible()
    }
    async function pickScope(name: string) {
      await scopeTrigger.click({ timeout: 10_000 })
      await page.getByRole('option', { name, exact: true }).click({ timeout: 10_000 })
    }

    try {
      await page.goto(`/_kanri/admin/themes/${theme}/edit`)
      await expect(page.locator('.activity-bar')).toBeVisible()
      await expectCleanBaseline(page)
      await openSiteColors(page)
      await expect(hexInput).toBeVisible()
      const original = await hexInput.inputValue()

      // Stay: same scope, edit kept.
      await edit('#aa0033')
      await pickScope('Homepage')
      await expect(prompt).toBeVisible()
      await page.getByTestId('leave-stay').click({ timeout: 10_000 })
      await expect(prompt).not.toBeVisible()
      await expect(scopeTrigger).toContainText('All pages')
      await expect(hexInput).toHaveValue('#aa0033')

      // Discard: the switch goes ahead and the edit is gone.
      await pickScope('Homepage')
      await page.getByTestId('leave-discard').click({ timeout: 10_000 })
      await expect(scopeTrigger).toContainText('Homepage')
      await expect(hexInput).toHaveValue(original)
      await expect(page.getByText('Unpublished changes')).not.toBeVisible()

      // A failed Save stays on the edited scope with the edit intact.
      await pickScope('All pages')
      await expect(scopeTrigger).toContainText('All pages')
      await edit('#aa0044')
      await page.route(`**/api/themes/${theme}/tokens?scope=default`, route =>
        route.request().method() === 'PUT' ? route.fulfill({ status: 500, body: '{"error":"disk full"}', contentType: 'application/json' }) : route.continue())
      await pickScope('Homepage')
      await page.getByTestId('leave-save').click({ timeout: 10_000 })
      await expect(prompt).not.toBeVisible()
      await expect(scopeTrigger).toContainText('All pages')
      await expect(hexInput).toHaveValue('#aa0044')
      await expect(page.getByRole('status').filter({ hasText: 'Publish failed. The previous version is still live.' })).toBeVisible()
      await expect(page.getByRole('button', { name: 'Publish', exact: true })).toBeEnabled()
      // The edit still counts as unpublished: switching scope asks again, and Stay keeps it.
      await pickScope('Homepage')
      await expect(prompt).toBeVisible()
      await page.getByTestId('leave-stay').click({ timeout: 10_000 })
      await expect(prompt).not.toBeVisible()
      await expect(scopeTrigger).toContainText('All pages')
      await expect(hexInput).toHaveValue('#aa0044')
    } finally {
      await page.unrouteAll({ behavior: 'ignoreErrors' })
      await request.patch('/api/settings/instance', { data: { 'site.homepage_theme': '' } })
      await request.delete(`/api/themes/${theme}`).catch(() => {})
    }
  })

  test('selecting a background effect marks as unsaved', async ({ page, request }) => {
    const theme = 'e2e-edit-dirty-fx'
    await request.delete(`/api/themes/${theme}`).catch(() => {})
    await request.post(`/api/themes`, { data: { name: theme, from: 'vanilla-base' } })
    try {
      await page.goto(`/_kanri/admin/themes/${theme}/edit`)
      await expect(page.locator('.activity-bar')).toBeVisible()

      await page.getByRole('button', { name: 'Background' }).click()
      await expectCleanBaseline(page)

      // Token mode exposes only the effect mode; pick a non-default effect.
      await page.locator('.bgfx-select').selectOption('starfield')
      await expect(page.getByText('Unpublished changes')).toBeVisible()
    } finally {
      await request.delete(`/api/themes/${theme}`).catch(() => {})
    }
  })

  test('Sky effect shows all option controls', async ({ page }) => {
    await page.goto(editUrl)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Background' }).click()
    await page.locator('.bgfx-select').selectOption('sky')

    // Time of Day segmented buttons.
    await expect(page.getByRole('button', { name: 'auto', exact: true })).toBeVisible()
    await expect(page.getByRole('button', { name: 'day', exact: true })).toBeVisible()
    await expect(page.getByRole('button', { name: 'sunset', exact: true })).toBeVisible()
    await expect(page.getByRole('button', { name: 'night', exact: true })).toBeVisible()

    // Range sliders.
    await expect(page.getByText('Clouds')).toBeVisible()
    await expect(page.getByText('Wind Speed')).toBeVisible()
    await expect(page.getByText('Ships')).toBeVisible()

    // Checkboxes.
    await expect(page.getByLabel('Zeppelins')).toBeVisible()
    await expect(page.getByLabel('Galleons')).toBeVisible()
    await expect(page.getByLabel('Castle')).toBeVisible()
    await expect(page.getByLabel('Mouse parallax')).toBeVisible()
  })

  test('Sky effect time-of-day buttons toggle correctly', async ({ page }) => {
    await page.goto(editUrl)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Background' }).click()
    await page.locator('.bgfx-select').selectOption('sky')

    // Default is 'day'.
    const dayBtn = page.locator('.bgfx-seg-btn').filter({ hasText: 'day' })
    await expect(dayBtn).toHaveClass(/bgfx-seg-active/)

    // Click night.
    await page.locator('.bgfx-seg-btn').filter({ hasText: 'night' }).click()
    await expect(page.locator('.bgfx-seg-btn').filter({ hasText: 'night' })).toHaveClass(/bgfx-seg-active/)
    await expect(dayBtn).not.toHaveClass(/bgfx-seg-active/)

    // Click auto.
    await page.locator('.bgfx-seg-btn').filter({ hasText: 'auto' }).click()
    await expect(page.locator('.bgfx-seg-btn').filter({ hasText: 'auto' })).toHaveClass(/bgfx-seg-active/)
  })

  test('Sky effect checkboxes toggle independently', async ({ page }) => {
    await page.goto(editUrl)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Background' }).click()
    await page.locator('.bgfx-select').selectOption('sky')

    // All checked by default.
    await expect(page.getByLabel('Zeppelins')).toBeChecked()
    await expect(page.getByLabel('Galleons')).toBeChecked()
    await expect(page.getByLabel('Castle')).toBeChecked()
    await expect(page.getByLabel('Mouse parallax')).toBeChecked()

    // Uncheck zeppelins.
    await page.getByLabel('Zeppelins').uncheck()
    await expect(page.getByLabel('Zeppelins')).not.toBeChecked()
    // Galleons should still be checked.
    await expect(page.getByLabel('Galleons')).toBeChecked()
  })

  test('Decoration panel shows empty state and add button', async ({ page }) => {
    await page.goto(editUrl)
    await expect(page.locator('.activity-bar')).toBeVisible()

    await page.getByRole('button', { name: 'Decoration' }).click()
    await expect(page.getByText('No decoration layers')).toBeVisible()
    await expect(page.getByRole('button', { name: 'Image layer' })).toBeVisible()
  })

  test('double-buffer preview has two iframes', async ({ page }) => {
    await page.goto(editUrl)
    await expect(page.locator('.activity-bar')).toBeVisible()

    const iframes = page.locator('iframe.preview-frame')
    await expect(iframes).toHaveCount(2)

    // One should be visible, one hidden.
    const visible = page.locator('iframe.preview-frame:not(.preview-frame-hidden)')
    const hidden = page.locator('iframe.preview-frame.preview-frame-hidden')
    await expect(visible).toHaveCount(1)
    await expect(hidden).toHaveCount(1)
  })
})

test.describe('Theme CRUD', () => {
  const THEME = 'e2e-crud-theme'

  test.afterAll(async ({ request }) => {
    // Ensure cleanup even if create test passes but delete test fails
    await request.delete(`/api/themes/${THEME}`)
  })

  test('create a new theme via UI', async ({ page }) => {
    await page.goto('/_kanri/themes')
    await expect(page.getByRole('heading', { name: 'Themes' })).toBeVisible()

    // Open the new theme form
    await page.getByRole('button', { name: 'New theme' }).click()

    // Create button should be disabled with empty name
    const createBtn = page.getByRole('button', { name: 'Create', exact: true })
    await expect(createBtn).toBeDisabled()

    // Fill the name
    await page.getByPlaceholder('e.g. cyberpunk-home').fill(THEME)
    await expect(createBtn).toBeEnabled()
    await createBtn.click()

    // Theme should appear in the list
    await expect(page.getByText(THEME)).toBeVisible({ timeout: 5000 })
  })

  test('delete a theme via UI', async ({ page, request }) => {
    // Ensure theme exists (request fixture carries auth from storageState)
    await request.post(`/api/themes`, {
      data: { name: THEME, from: 'vanilla-base' },
    })

    await page.goto('/_kanri/themes')
    await expect(page.getByText(THEME)).toBeVisible({ timeout: 5000 })

    // Click delete scoped to the row containing our theme name
    const row = page.locator('.theme-card, tr', { hasText: THEME })
    await row.getByTitle('Delete').click()
    await page.getByRole('dialog').getByRole('button', { name: 'Delete', exact: true }).click()

    // The dialog's title holds the theme's name too, so wait for it to go first.
    await expect(page.getByRole('dialog')).toHaveCount(0)
    const card = page.locator('.theme-card').filter({ has: page.locator('.theme-name', { hasText: new RegExp(`^${THEME}$`) }) })
    await expect(card).toHaveCount(0)
  })

  test('default theme has no delete button', async ({ page }) => {
    await page.goto('/_kanri/themes')
    await expect(page.getByText('Built-in')).toBeVisible({ timeout: 5000 })

    // Default theme uses v-if — no Delete button rendered for it.
    // Scope to the theme card containing the "Built-in" badge.
    const defaultCard = page.locator('.theme-card').filter({ hasText: 'Built-in' })
    // The footer actions should only have a Duplicate button, no Delete
    await expect(defaultCard.getByTitle('Delete')).not.toBeVisible()
  })
})
