import { test, expect, type Page } from './fixtures'
import { apiFetch } from './_helpers'

// The space Portal tab (/_kanri/s/<slug>/portal) edits the space's landing-page
// sections (spaces.sections_json) — the scope-aware counterpart of the instance
// Portal. The scaffold "example" blog space starts with no explicit sections, so
// the editor shows the effective expansion of the default preset: one Posts row.
// Saving PATCHes /settings/space/example with the explicit list and clears
// the preset. In the collapsed posts model the arrangement lives in each
// section's `section_style` (grid / lead / columns / …), so the row label is
// just the type ("Posts" / "Masthead") and the arrangement is verified via
// the API read-back.
const PORTAL = '/_kanri/s/example/portal'

async function waitForPortalLoaded(page: Page) {
  await expect(page.getByTestId('space-portal')).toBeVisible({ timeout: 10_000 })
  await expect(page.getByTestId('portal-add-section')).toBeVisible()
}

async function clickSaveAndWait(page: Page) {
  const resp = page.waitForResponse(r =>
    r.url().includes('/settings/space/example') && r.request().method() === 'PATCH')
  await page.getByTestId('portal-save').click()
  await resp
  await expect(page.getByTestId('portal-save')).toBeDisabled({ timeout: 10_000 })
}

test.describe('Space Portal', { tag: '@heavy' }, () => {
  // All tests edit the same space's sections — run serially.
  test.describe.configure({ mode: 'serial' })

  test.beforeAll(async () => {
    // Workers persist across specs, so another portal test may have saved Hero.
    const reset = await apiFetch('/settings/space/example', {
      method: 'PATCH',
      body: JSON.stringify({ sections: null, layout: null }),
    })
    if (!reset.ok) throw new Error('Reset portal sections failed: ' + reset.status + ' ' + await reset.text())
  })

  test('shows the effective preset expansion for an untouched space', async ({ page }) => {
    await page.goto(PORTAL)
    await waitForPortalLoaded(page)
    // No explicit sections + no preset → expandPreset falls back to one grid row.
    await expect(page.getByTestId('portal-section-row')).toHaveCount(1)
    await expect(page.locator('.row-label')).toHaveText(['Posts'])
    // Untouched state is not dirty.
    await expect(page.getByTestId('portal-save')).toBeDisabled()
  })

  test('add + save persists explicit sections (reload and API read-back)', async ({ page }) => {
    await page.goto(PORTAL)
    await waitForPortalLoaded(page)

    await page.getByTestId('portal-add-section').click()

    await page.getByTestId('portal-add-posts').click()
    await expect(page.getByTestId('portal-section-row')).toHaveCount(2)
    await clickSaveAndWait(page)

    // Reload: the editor now shows the explicit list, not a preset expansion.
    await page.reload()
    await waitForPortalLoaded(page)
    await expect(page.locator('.row-label')).toHaveText(['Posts', 'Posts'])

    // API read-back: the sections round-tripped to the backend. The arrangement
    // is the `section_style` (both default to grid — `addSection` applies the
    // field default), which the generic "Posts" row label no longer encodes.
    const space = await (await page.request.get('/api/spaces/example')).json()
    expect(space.sections).toHaveLength(2)
    expect(space.sections[1].type).toBe('posts')
    expect(space.sections.map((s: { section_style?: string }) => s.section_style)).toEqual(['grid', 'grid'])
    expect(space.layout ?? null).toBeNull()

    // Cleanup: back to a single grid section.
    await page.locator('[title="Remove"]').last().click()
    await expect(page.getByTestId('portal-section-row')).toHaveCount(1)
    await clickSaveAndWait(page)
  })

  test('preset quick-start replaces the list and survives a save', async ({ page }) => {
    await page.goto(PORTAL)
    await waitForPortalLoaded(page)

    // The preset row renders the wireframe picker; pick Broadsheet → masthead +
    // lead + columns. Every posts row labels as "Posts"; the masthead as "Masthead".
    await page.locator('.preset-card', { hasText: 'Broadsheet' }).click()
    await expect(page.locator('.row-label')).toHaveText(['Masthead', 'Posts', 'Posts'])
    await clickSaveAndWait(page)

    await page.reload()
    await waitForPortalLoaded(page)
    await expect(page.locator('.row-label')).toHaveText(['Masthead', 'Posts', 'Posts'])

    // API read-back: the Broadsheet arrangement persisted as section styles —
    // the meaningful check the row labels can no longer carry.
    const space = await (await page.request.get('/api/spaces/example')).json()
    expect(space.sections.map((s: { type: string; section_style?: string }) => s.section_style ?? s.type))
      .toEqual(['masthead', 'lead', 'columns'])

    // Cleanup: back to the single default grid.
    await page.locator('.preset-card', { hasText: 'Cards' }).click()
    await expect(page.getByTestId('portal-section-row')).toHaveCount(1)
    await clickSaveAndWait(page)
  })
})
