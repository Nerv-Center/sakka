import { addPortalSection } from './_portal'
import { finishBuild } from './_build'
import { test, expect } from './fixtures'

for (const editor of ['layout', 'portal']) {
  test(`${editor} collapses into full-width panes before the preview gets squeezed`, async ({ page }) => {
    await page.setViewportSize({ width: 900, height: 1000 })
    await page.goto(`/_kanri/admin/${editor}`)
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
}

for (const theme of ['light', 'dark'] as const) {
  test(`layout and portal fit phones and keep every pane reachable in ${theme}`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' })
    for (const editor of ['layout', 'portal']) {
      await page.goto(`/_kanri/admin/${editor}`)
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
          if (editor === 'layout') {
            await page.getByRole('button', { name: 'Navigation & post details', exact: true }).click()
            expect(await controls.evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
            await page.getByRole('button', { name: 'Navigation & post details', exact: true }).click()
          }
          await switcher.getByRole('button', { name: 'Preview', exact: true }).click()
          await expect(preview).toBeVisible()
          const box = await preview.boundingBox()
          expect(box!.x + box!.width).toBeLessThanOrEqual(width + 1)
          expect(box!.width).toBeGreaterThan(width - 90)
          if (editor === 'layout') {
            const invitation = preview.getByRole('button', { name: 'Space cards', exact: true })
            await invitation.click()
            await expect(invitation).toHaveClass(/preview-tab-active/)
          }
          await switcher.getByRole('button', { name: 'Controls', exact: true }).click()
        }
        expect(await page.locator('.kanri-surface').evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
        const activeCategory = page.locator('.kanri-subnav-item.on')
        // Scroll offsets round to pixels; allow the fractional-pixel edge.
        await expect(activeCategory).toBeInViewport({ ratio: 0.99 })
        const save = page.getByRole('button', { name: editor === 'layout' ? 'Publish' : 'Save', exact: true })
        const box = await save.boundingBox()
        expect(box!.x + box!.width).toBeLessThanOrEqual(width + 1)
        if (width === 540 || width === 1280) await page.screenshot({ path: testInfo.outputPath(`${editor}-${theme}-${width}.png`) })
      }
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

test('portal edits survive pane switches and save on a phone', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 1000 })
  await page.goto('/_kanri/admin/portal')
  const controls = page.getByTestId('editor-controls')
  const add = page.getByTestId('portal-add-section')
  await expect(add).toBeVisible()
  const before = await page.getByTestId('portal-section-row').count()
  await add.click()
  await page.getByTestId('portal-add-text').click()
  await expect(page.getByTestId('portal-section-row')).toHaveCount(before + 1)
  const switcher = page.getByRole('group', { name: 'Editor view', exact: true })
  await switcher.getByRole('button', { name: 'Preview', exact: true }).click()
  await expect(controls).toBeHidden()
  await switcher.getByRole('button', { name: 'Controls', exact: true }).click()
  await expect(page.getByTestId('portal-section-row')).toHaveCount(before + 1)
  const saved = page.waitForResponse(response => response.url().includes('/portal/config') && response.request().method() === 'PUT')
  const built = page.waitForResponse(response => response.url().endsWith('/api/build') && response.request().method() === 'POST', { timeout: 60000 })
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  expect((await saved).ok()).toBe(true)
  expect((await finishBuild(page.request, await built)).status).toBe('succeeded')
  await expect(page.getByRole('button', { name: 'Save', exact: true })).toBeDisabled()
  await page.reload()
  await expect(page.getByTestId('portal-section-row')).toHaveCount(before + 1)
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
