import { test, expect } from './fixtures'

test('portal layout choices keep content-sized heights at every editor width', async ({ page }, testInfo) => {
  await page.emulateMedia({ colorScheme: 'dark', reducedMotion: 'reduce' })
  await page.setViewportSize({ width: 940, height: 1042 })
  await page.goto('/_kanri/admin/portal')
  // Include text fields so this also covers mixed-section layouts independently.
  await page.getByTestId('portal-add-section').click()
  await page.getByTestId('portal-add-text').click()
  await page.getByTestId('portal-add-section').click()
  await page.getByTestId('portal-add-spaces').click()
  const section = page.getByTestId('portal-section-row').last()
  const cards = section.locator('.preset-card')
  await expect(cards).toHaveCount(5)
  for (const width of [940, 1440, 540, 390, 320]) {
    await page.setViewportSize({ width, height: 1042 })
    await cards.first().scrollIntoViewIfNeeded()
    await page.screenshot({ path: testInfo.outputPath(`portal-choices-${width}.png`) })
    const measurements = await cards.evaluateAll(items => items.map(item => {
      const rect = item.getBoundingClientRect()
      const label = item.querySelector('.preset-label')!.getBoundingClientRect()
      return { width: rect.width, height: rect.height, bottomGap: rect.bottom - label.bottom }
    }))
    for (const card of measurements) {
      // Allow wrapping labels and diagrams, but no empty vertical stretch.
      expect(card.bottomGap).toBeLessThan(32)
      expect(card.height).toBeLessThan(240)
    }
    expect(await page.getByTestId('editor-controls').evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
  }
  const limit = section.getByTestId('stepper-value')
  await limit.fill('8')
  await limit.press('Tab')
  await expect(limit).toHaveValue('8')
  const reset = section.getByTestId('stepper-reset')
  await reset.scrollIntoViewIfNeeded()
  await expect(reset).toBeInViewport()
  await reset.click()
  await expect(limit).toHaveValue('6')
  await expect(reset).toBeHidden()
  const magazine = cards.filter({ hasText: 'Magazine' })
  await magazine.click()
  await expect(magazine).toHaveClass(/selected/)
  const list = cards.filter({ hasText: 'Dense text list' })
  await list.focus()
  await page.keyboard.press('Enter')
  await expect(list).toHaveClass(/selected/)
})
