import { addPortalSection } from './_portal'
import { test, expect } from './fixtures'

for (const route of ['/admin/portal', '/s/example/portal']) {
  test(`${route} changes pane mode only once as the window narrows or grows`, async ({ page }, testInfo) => {
    await page.setViewportSize({ width: 1440, height: 1000 })
    await page.goto(`/_kanri${route}`)
    const space = route.startsWith('/s/')
    const rows = page.locator(space ? '.desktop-outline .section-name' : '[data-testid=portal-section-row]')
    if (space) await addPortalSection(page, 'Posts')
    else {
      await page.getByTestId('portal-add-section').click()
      await page.getByTestId('portal-add-text').click()
    }
    const count = await rows.count()
    const widths = [1440, 1280, 1200, 1180, 1175, 1174, 1173, 1160, 1120, 1091, 1090, 1089, 1024, 967, 966, 965, 900, 768, 390, 320]
    const samples: { width: number; editorWidth: number; sidebar: boolean; compact: boolean }[] = []
    for (const width of [...widths, ...widths.slice().reverse()]) {
      await page.setViewportSize({ width, height: 1000 })
      // Both the workspace and editor observe width. Let their resize deliveries
      // and Vue updates settle before reading the resulting visible pane mode.
      await page.evaluate(() => new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(() => resolve())))))
      const sample = await page.locator(space ? '.section-editor' : '.sections-editor').evaluate(el => ({
        width: window.innerWidth,
        editorWidth: el.getBoundingClientRect().width,
        sidebar: !document.querySelector('.workspace-layout--horizontal'),
        compact: [...el.querySelectorAll('.pane-tabs, [aria-label="Editor view"]')].some(node => getComputedStyle(node).display !== 'none'),
      }))
      samples.push(sample)
      await expect(rows).toHaveCount(count)
      expect(await page.locator('.kanri-surface').evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true)
    }
    await testInfo.attach('responsive-widths', { body: JSON.stringify(samples, null, 2), contentType: 'application/json' })
    console.log(JSON.stringify({ route, samples }))
    const shrinking = samples.slice(0, widths.length)
    const growing = samples.slice(widths.length)
    let becameCompact = false
    for (const sample of shrinking) {
      if (becameCompact) expect(sample.compact, `compact editor expanded again at ${sample.width}px: ${JSON.stringify(sample)}`).toBe(true)
      becameCompact ||= sample.compact
    }
    expect(shrinking[0]!.compact).toBe(false)
    expect(shrinking.at(-1)!.compact).toBe(true)
    expect(growing.map(s => s.compact)).toEqual(shrinking.map(s => s.compact).reverse())
    await page.setViewportSize({ width: 390, height: 1000 })
    const switcher = space ? page.locator('.pane-tabs') : page.getByRole('group', { name: 'Editor view', exact: true })
    await switcher.getByRole('button', { name: 'Preview', exact: true }).click()
    for (const width of [1090, 1174, 1280, 1173, 1091, 966, 390]) {
      await page.setViewportSize({ width, height: 1000 })
      await expect(page.locator(space ? '.preview-pane' : '[data-testid=editor-preview]')).toBeVisible()
    }
    await expect(switcher.getByRole('button', { name: 'Preview', exact: true })).toHaveAttribute('aria-pressed', 'true')
    await switcher.getByRole('button', { name: 'Controls', exact: true }).click()
    await expect(rows).toHaveCount(count)
  })
}
