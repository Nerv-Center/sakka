import { addPortalSection, homePortalState, publishHomeDraft, saveHomePortal } from './_portal'
import { finishBuild } from './_build'
import { test, expect, type Page } from './fixtures'

// The home Portal and space Portals share one workspace; editor-breakpoints.spec.ts
// covers the width where its panes switch.

/**
 * The current page's entry in the section navigation is on screen. At phone
 * widths (600px or narrower, HybridShell.vue:55) the shell leaves that
 * navigation out and the menu button replaces it.
 */
async function expectShellNavigationReachable(page: Page, width: number) {
  if (width <= 600) {
    await expect(page.locator('.kanri-subnav')).toHaveCount(0)
    await expect(page.getByTestId('kanri-menu-button')).toBeInViewport()
  } else {
    // Scroll offsets round to pixels; allow the fractional-pixel edge.
    await expect(page.locator('.kanri-subnav-item.on')).toBeInViewport({ ratio: 0.99 })
  }
}

test('layout collapses into full-width panes before the preview gets squeezed', async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 1000 })
  await page.goto('/_kanri/admin/layout')
  const switcher = page.getByRole('group', { name: 'Editor view', exact: true })
  await expect(switcher).toBeVisible()
  await expect(switcher.getByRole('button', { name: 'Controls', exact: true })).toHaveAttribute('aria-pressed', 'true')
  const controls = page.getByTestId('editor-controls')
  const preview = page.getByTestId('editor-preview')
  await expect(controls).toBeVisible()
  await expect(preview).toBeHidden()
  await switcher.getByRole('button', { name: 'Preview', exact: true }).click()
  await expect(controls).toBeHidden()
  await expect(preview).toBeVisible()
  const box = await preview.boundingBox()
  expect(box!.width).toBeGreaterThan(750)
  await switcher.getByRole('button', { name: 'Controls', exact: true }).click()
  await expect(controls).toBeVisible()
})

// Outside phone widths the shell's rail takes 66px (HybridShell.vue:335) and the
// section navigation sits above the page up to a 1174px window
// (WorkspaceNavigation.vue:23-24: 208px sidebar + EDITOR_SPLIT_MIN_WIDTH 900),
// so the workspace is the window width minus 66px. It stacks its panes behind
// tabs at 800px or narrower (DocumentWorkspace.vue:271): a 860px window gives
// 794px, a 900px window 834px.
test('home Portal stacks its panes behind tabs below the workspace breakpoint', async ({ page }) => {
  await page.setViewportSize({ width: 860, height: 1000 })
  await page.goto('/_kanri/admin/portal')
  await expect(page.getByTestId('save-draft')).toBeEnabled()
  const workspace = page.locator('.section-editor')
  expect((await workspace.boundingBox())!.width).toBeLessThanOrEqual(800)
  const switcher = page.locator('.pane-tabs')
  const controls = page.locator('.inspector')
  const preview = page.locator('.preview-pane')
  await expect(switcher).toBeVisible()
  await expect(switcher.getByRole('button', { name: 'Controls', exact: true })).toHaveAttribute('aria-pressed', 'true')
  await expect(controls).toBeVisible()
  await expect(preview).toBeHidden()
  const width = (await workspace.boundingBox())!.width
  expect(Math.abs((await controls.boundingBox())!.width - width)).toBeLessThanOrEqual(1)
  await switcher.getByRole('button', { name: 'Preview', exact: true }).click()
  await expect(controls).toBeHidden()
  await expect(preview).toBeVisible()
  expect(Math.abs((await preview.boundingBox())!.width - width)).toBeLessThanOrEqual(1)
  await switcher.getByRole('button', { name: 'Controls', exact: true }).click()
  await expect(controls).toBeVisible()
})

test('home Portal shows controls and preview side by side above the workspace breakpoint', async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 1000 })
  await page.goto('/_kanri/admin/portal')
  await expect(page.getByTestId('save-draft')).toBeEnabled()
  expect((await page.locator('.section-editor').boundingBox())!.width).toBeGreaterThan(800)
  const controls = page.locator('.inspector')
  const preview = page.locator('.preview-pane')
  await expect(page.locator('.pane-tabs')).toBeHidden()
  await expect(controls).toBeVisible()
  await expect(preview).toBeVisible()
  const c = (await controls.boundingBox())!, p = (await preview.boundingBox())!
  expect(p.x).toBeGreaterThanOrEqual(c.x + c.width - 1)
  expect(Math.abs(p.y - c.y)).toBeLessThanOrEqual(1)
})

for (const theme of ['light', 'dark'] as const) {
  test(`layout fits phones and keeps every pane reachable in ${theme}`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' })
    await page.goto('/_kanri/admin/layout')
    for (const width of [1280, 800, 760, 540, 390, 320]) {
      await page.setViewportSize({ width, height: width <= 540 ? 840 : 1000 })
      const switcher = page.getByRole('group', { name: 'Editor view', exact: true })
      const controls = page.getByTestId('editor-controls')
      const preview = page.getByTestId('editor-preview')
      if (width === 1280) {
        await expect(switcher).toBeHidden()
        await expect(controls).toBeVisible()
        await expect(preview).toBeVisible()
        expect((await preview.boundingBox())!.width).toBeGreaterThan(450)
      } else {
        await expect(switcher).toBeVisible()
        await switcher.getByRole('button', { name: 'Controls', exact: true }).click()
        await expect(controls).toBeVisible()
        expect(await controls.evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
        await page.getByRole('button', { name: 'Navigation & post details', exact: true }).click()
        expect(await controls.evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
        await page.getByRole('button', { name: 'Navigation & post details', exact: true }).click()
        await switcher.getByRole('button', { name: 'Preview', exact: true }).click()
        await expect(preview).toBeVisible()
        const box = await preview.boundingBox()
        expect(box!.x + box!.width).toBeLessThanOrEqual(width + 1)
        expect(box!.width).toBeGreaterThan(width - 90)
        const invitation = preview.getByRole('button', { name: 'Space cards', exact: true })
        await invitation.click()
        await expect(invitation).toHaveClass(/preview-tab-active/)
        await switcher.getByRole('button', { name: 'Controls', exact: true }).click()
      }
      expect(await page.locator('.kanri-surface').evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
      await expectShellNavigationReachable(page, width)
      const save = page.getByRole('button', { name: 'Publish', exact: true })
      const box = await save.boundingBox()
      expect(box!.x + box!.width).toBeLessThanOrEqual(width + 1)
      if (width === 540 || width === 1280) await page.screenshot({ path: testInfo.outputPath(`layout-${theme}-${width}.png`) })
    }
  })

  test(`home Portal keeps its navigation and actions on screen at phone widths in ${theme}`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' })
    await page.goto('/_kanri/admin/portal')
    await expect(page.getByTestId('save-draft')).toBeEnabled()
    for (const width of [1280, 800, 760, 540, 390, 320]) {
      await page.setViewportSize({ width, height: width <= 540 ? 840 : 1000 })
      expect(await page.locator('.kanri-surface').evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
      await expectShellNavigationReachable(page, width)
      for (const action of [page.getByTestId('save-draft'), page.getByTestId('publish-page')]) {
        await expect(action).toBeInViewport()
        const box = (await action.boundingBox())!
        expect(box.x + box.width).toBeLessThanOrEqual(width + 1)
      }
      if (width === 540 || width === 1280) await page.screenshot({ path: testInfo.outputPath(`portal-${theme}-${width}.png`) })
    }
  })
}

test('layout drafts survive pane switches and resizing, then save and reload', async ({ page }) => {
  await page.setViewportSize({ width: 540, height: 1000 })
  await page.goto('/_kanri/admin/layout')
  const controls = page.getByTestId('editor-controls')
  const sticky = controls.getByRole('switch', { name: 'Sticky navigation', exact: true })
  await page.getByRole('button', { name: 'Navigation & post details', exact: true }).click()
  await expect(sticky).toBeVisible()
  const wasChecked = await sticky.getAttribute('aria-checked')
  await sticky.click()
  const next = wasChecked === 'true' ? 'false' : 'true'
  const switcher = page.getByRole('group', { name: 'Editor view', exact: true })
  await switcher.getByRole('button', { name: 'Preview', exact: true }).click()
  await page.setViewportSize({ width: 1280, height: 1000 })
  await expect(sticky).toHaveAttribute('aria-checked', next)
  await page.setViewportSize({ width: 540, height: 1000 })
  await switcher.getByRole('button', { name: 'Controls', exact: true }).click()
  await expect(sticky).toHaveAttribute('aria-checked', next)
  await expect(controls.getByText('Page width', { exact: true })).toBeVisible()
  const build = page.waitForResponse(response => response.request().method() === 'POST' && response.url().endsWith('/api/build'))
  await page.getByRole('button', { name: 'Publish', exact: true }).click()
  expect((await finishBuild(page.request, await build)).status).toBe('succeeded')
  await expect(page.getByRole('button', { name: 'Publish', exact: true })).toBeDisabled()
  await page.reload()
  await page.getByRole('button', { name: 'Navigation & post details', exact: true }).click()
  await expect(sticky).toHaveAttribute('aria-checked', next)
})

test('home Portal edits survive pane switches and save on a phone', async ({ page, request }) => {
  const original = (await homePortalState(request)).draft
  try {
    await page.setViewportSize({ width: 390, height: 1000 })
    await page.goto('/_kanri/admin/portal')
    await expect(page.getByTestId('save-draft')).toBeEnabled()
    const rows = page.locator('.desktop-outline .section-name')
    const before = await rows.count()
    await addPortalSection(page, 'Text')
    await expect(rows).toHaveCount(before + 1)
    const switcher = page.locator('.pane-tabs')
    await switcher.getByRole('button', { name: 'Preview', exact: true }).click()
    await expect(page.locator('.preview-pane')).toBeVisible()
    await expect(page.locator('.inspector')).toBeHidden()
    await switcher.getByRole('button', { name: 'Controls', exact: true }).click()
    await expect(rows).toHaveCount(before + 1)
    const saved = await saveHomePortal(page)
    expect(saved.draft.document.sections).toHaveLength(original.document.sections.length + 1)
    await page.reload()
    await expect(page.getByTestId('save-draft')).toBeEnabled()
    await expect(rows).toHaveCount(before + 1)
  } finally {
    await publishHomeDraft(request, original)
  }
})
test('space portals share the narrow editor without losing added sections', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 840 })
  await page.goto('/_kanri/s/example/portal')
  const switcher = page.locator('.pane-tabs')
  await expect(switcher).toBeVisible()
  // The pane tabs show while the portal still loads; the Add section button
  // shows once its sections are on screen, so the count includes them.
  await expect(page.locator('.inspector-head').getByRole('button', { name: 'Add section', exact: true })).toBeVisible()
  const before = await page.locator('.desktop-outline .section-name').count()
  await addPortalSection(page, 'Posts')
  await expect(page.locator('.desktop-outline .section-name')).toHaveCount(before + 1)
  await switcher.getByRole('button', { name: 'Preview', exact: true }).click()
  await expect(page.locator('.preview-pane')).toBeVisible()
  await switcher.getByRole('button', { name: 'Controls', exact: true }).click()
  await expect(page.locator('.desktop-outline .section-name')).toHaveCount(before + 1)
  expect(await page.locator('.inspector').evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
})
