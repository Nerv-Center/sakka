import { test, expect } from './fixtures'

const rulesUrl = '/_kanri/admin/firewall/rules'

for (const theme of ['dark', 'light'] as const) {
  test(`firewall rule dialog fits small screens and has readable fields in ${theme}`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' })
    await page.goto(rulesUrl)
    await page.getByTestId('fw-rule-add').click()
    const dialog = page.getByRole('dialog', { name: 'Add firewall rule' })
    const address = page.getByTestId('fw-rule-modal-ip')
    await expect(address).toBeFocused()
    await address.fill('2001:db8::/32')

    for (const width of [1100, 540, 390, 320]) {
      await page.setViewportSize({ width, height: 740 })
      const bounds = await dialog.boundingBox()
      expect(bounds).not.toBeNull()
      expect(bounds!.x).toBeGreaterThanOrEqual(15)
      expect(bounds!.x + bounds!.width).toBeLessThanOrEqual(width - 15)
      expect(await dialog.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
      expect(await page.getByTestId('fw-rule-modal-form').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
      await expect(page.getByTestId('fw-rule-modal-commit')).toBeInViewport()
      if (width === 390 || width === 1100) {
        await dialog.screenshot({ path: testInfo.outputPath(`firewall-dialog-${theme}-${width}.png`) })
      }
    }

    for (const control of [address, page.getByTestId('fw-rule-modal-note'), page.getByTestId('fw-rule-modal-commit')]) {
      const contrast = await control.evaluate(el => {
        const ctx = document.createElement('canvas').getContext('2d')!
        function luminance(color: string) {
          ctx.fillStyle = color
          ctx.fillRect(0, 0, 1, 1)
          const [r, g, b] = Array.from(ctx.getImageData(0, 0, 1, 1).data).slice(0, 3).map(value => {
            const s = value / 255
            return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4
          })
          return r! * 0.2126 + g! * 0.7152 + b! * 0.0722
        }
        const styles = getComputedStyle(el)
        const fg = luminance(styles.color)
        const bg = luminance(styles.backgroundColor)
        return (Math.max(fg, bg) + 0.05) / (Math.min(fg, bg) + 0.05)
      })
      expect(contrast).toBeGreaterThanOrEqual(4.5)
    }

    await page.setViewportSize({ width: 390, height: 420 })
    await expect(page.getByTestId('fw-rule-modal-commit')).toBeInViewport()
    const bounds = await dialog.boundingBox()
    expect(bounds!.height).toBeLessThanOrEqual(388)
    await page.getByTestId('fw-rule-modal-commit').focus()
    // Tab never reaches the page behind the modal. After the last control
    // Chromium hands focus to the browser chrome, leaving the body active;
    // Shift+Tab brings it back to the last control.
    await page.keyboard.press('Tab')
    expect(await dialog.evaluate(el => {
      const active = document.activeElement
      return active === document.body || el.contains(active)
    })).toBe(true)
    await page.keyboard.press('Shift+Tab')
    await expect(page.getByTestId('fw-rule-modal-commit')).toBeFocused()
    await page.keyboard.press('/')
    await expect(dialog).toBeVisible()
    await expect(page.getByRole('dialog')).toHaveCount(1)
    await expect(page.getByTestId('fw-rule-modal-commit')).toBeFocused()
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
    await expect(page.getByTestId('fw-rule-add')).toBeFocused()
  })
}

test('firewall dialog locks a pending draft, preserves errors, and supports keyboard retry', async ({ page }) => {
  let release!: () => void
  let requested!: () => void
  const requestStarted = new Promise<void>(resolve => { requested = resolve })
  const pending = new Promise<void>(resolve => { release = resolve })
  await page.route('**/api/admin/firewall/allowlist', async route => {
    if (route.request().method() !== 'POST') return route.continue()
    requested()
    await pending
    await route.fulfill({ status: 409, json: { error: 'This address is already allowed' } })
  })
  await page.goto(rulesUrl)
  await page.getByTestId('fw-rule-add').click()
  const dialog = page.getByRole('dialog')
  const address = page.getByTestId('fw-rule-modal-ip')
  const note = page.getByTestId('fw-rule-modal-note')
  const block = dialog.getByRole('radio', { name: 'Block', exact: true })
  const allow = dialog.getByRole('radio', { name: 'Allow', exact: true })
  await address.fill('203.0.113.178')
  await note.fill('Repeated scraping')
  await block.focus()
  await page.keyboard.press('ArrowRight')
  await expect(allow).toBeChecked()
  await expect(page.getByTestId('fw-rule-modal-commit')).toHaveText('Add allow rule')
  await note.press('Enter')
  await requestStarted
  await expect(address).toBeDisabled()
  await expect(note).toBeDisabled()
  await expect(allow).toBeDisabled()
  await expect(dialog.getByRole('button', { name: 'Close', exact: true })).toBeDisabled()
  // Escape is not a user activation, so the browser refuses to let a dialog
  // keep a second Escape in a row: it closes even a busy one. mood-web opens
  // it again. Three presses, since Chromium may drop the first one while
  // focus sits on a control that just became disabled.
  await dialog.evaluate(el => {
    const cancels: boolean[] = []
    ;(window as unknown as { cancels: boolean[] }).cancels = cancels
    el.addEventListener('cancel', event => cancels.push(event.cancelable))
  })
  for (let i = 0; i < 3; i++) await page.keyboard.press('Escape')
  await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 50)))
  expect(await page.evaluate(() => (window as unknown as { cancels: boolean[] }).cancels)).toContain(false)
  await expect(dialog).toBeVisible()
  expect(await dialog.evaluate(el => el.matches(':modal'))).toBe(true)
  release()
  const error = page.getByTestId('fw-rule-modal-error')
  await expect(error).toContainText('This address is already allowed')
  await expect(error).toBeFocused()
  await expect(address).toHaveValue('203.0.113.178')
  await expect(note).toHaveValue('Repeated scraping')
  await expect(allow).toBeChecked()
  await expect(address).toBeEnabled()
  await block.check()
  const created = page.waitForResponse(r => r.url().endsWith('/api/admin/firewall/blocklist') && r.request().method() === 'POST')
  await note.press('Enter')
  expect((await created).ok()).toBe(true)
  await expect(dialog).toHaveCount(0)
  await expect(page.getByTestId('fw-rule-row').filter({ hasText: '203.0.113.178' })).toContainText('Repeated scraping')
})

test('an invalid address is rejected without closing or losing the draft', async ({ page }) => {
  await page.goto(rulesUrl)
  await page.getByTestId('fw-rule-add').click()
  const address = page.getByTestId('fw-rule-modal-ip')
  await address.fill('not-an-ip')
  await address.press('Enter')
  await expect(page.getByTestId('fw-rule-modal-error')).toBeVisible()
  await expect(page.getByTestId('fw-rule-modal-error')).toBeFocused()
  await expect(address).toHaveValue('not-an-ip')
  await expect(page.getByRole('dialog')).toBeVisible()
  await expect(page.getByTestId('fw-rule-modal-commit')).toBeEnabled()
})
