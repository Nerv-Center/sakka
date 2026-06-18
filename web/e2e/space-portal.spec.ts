import { test, expect, type Page } from './fixtures'

// The space Portal tab (/_kanri/s/<slug>/portal) edits the space's landing-page
// sections (spaces.sections_json) — the scope-aware counterpart of the instance
// Portal. The scaffold "example" blog space starts with no explicit sections,
// so the editor shows the effective expansion of the default preset: one
// Card Grid row. Saving PUTs /spaces/example/settings with the explicit list
// and clears the preset.
const PORTAL = '/_kanri/s/example/portal'

async function waitForPortalLoaded(page: Page) {
  await expect(page.getByTestId('space-portal')).toBeVisible({ timeout: 10_000 })
  await expect(page.getByTestId('portal-add-post_list')).toBeVisible()
}

async function clickSaveAndWait(page: Page) {
  const resp = page.waitForResponse(r =>
    r.url().includes('/spaces/example/settings') && r.request().method() === 'PUT')
  await page.getByTestId('portal-save').click()
  await resp
  await expect(page.getByTestId('portal-save')).toBeDisabled({ timeout: 10_000 })
}

test.describe('Space Portal', { tag: '@heavy' }, () => {
  // All tests edit the same space's sections — run serially.
  test.describe.configure({ mode: 'serial' })

  test('shows the effective preset expansion for an untouched space', async ({ page }) => {
    await page.goto(PORTAL)
    await waitForPortalLoaded(page)
    // No explicit sections + no preset → resolve_sections falls back to cards.
    await expect(page.getByTestId('portal-section-row')).toHaveCount(1)
    await expect(page.locator('.row-label')).toHaveText(['Card Grid'])
    // Untouched state is not dirty.
    await expect(page.getByTestId('portal-save')).toBeDisabled()
  })

  test('add + save persists explicit sections (reload and API read-back)', async ({ page }) => {
    await page.goto(PORTAL)
    await waitForPortalLoaded(page)

    await page.getByTestId('portal-add-post_list').click()
    await expect(page.getByTestId('portal-section-row')).toHaveCount(2)
    await clickSaveAndWait(page)

    // Reload: the editor now shows the explicit list, not a preset expansion.
    await page.reload()
    await waitForPortalLoaded(page)
    await expect(page.locator('.row-label')).toHaveText(['Card Grid', 'Dense List'])

    // API read-back: the sections round-tripped to the backend.
    const space = await (await page.request.get('/api/spaces/example')).json()
    expect(space.sections).toHaveLength(2)
    expect(space.sections[1].type).toBe('post_list')
    expect(space.layout ?? null).toBeNull()

    // Cleanup: back to a single grid section.
    await page.locator('[title="Remove"]').last().click()
    await expect(page.getByTestId('portal-section-row')).toHaveCount(1)
    await clickSaveAndWait(page)
  })

  test('preset quick-start replaces the list and survives a save', async ({ page }) => {
    await page.goto(PORTAL)
    await waitForPortalLoaded(page)

    // The preset row renders the wireframe picker; pick Broadsheet.
    await page.locator('.preset-card', { hasText: 'Broadsheet' }).click()
    await expect(page.locator('.row-label')).toHaveText(['Masthead', 'Lead Story', 'Story Columns'])
    await clickSaveAndWait(page)

    await page.reload()
    await waitForPortalLoaded(page)
    await expect(page.locator('.row-label')).toHaveText(['Masthead', 'Lead Story', 'Story Columns'])

    // Cleanup: back to the single default grid.
    await page.locator('.preset-card', { hasText: 'Cards' }).click()
    await expect(page.getByTestId('portal-section-row')).toHaveCount(1)
    await clickSaveAndWait(page)
  })
})
