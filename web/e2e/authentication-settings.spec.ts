import { test, expect } from './fixtures'
import { resizeViewport } from './_helpers'

const url = '/_kanri/admin/settings/security'
let policyBefore: string
const zones = () => ({
  local: { allowed: true, mfa: 'optional' },
  lan: { allowed: true, mfa: 'optional' },
  wan: { allowed: true, mfa: 'optional' },
})

test.beforeEach(async ({ request }) => {
  const instance = await (await request.get('/api/settings/instance')).json()
  policyBefore = instance.values['security.mac_config'] ?? '{}'
  const config = { roles: { admin: zones(), user: zones() }, users: { 1: zones() } }
  expect((await request.patch('/api/settings/instance', { data: { 'security.mac_config': JSON.stringify(config) } })).ok()).toBe(true)
})
test.afterEach(async ({ request }) => {
  expect((await request.patch('/api/settings/instance', { data: { 'security.mac_config': policyBefore } })).ok()).toBe(true)
})

for (const theme of ['dark', 'light'] as const) {
  test(`network controls fit narrow panels in ${theme}`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' })
    await page.goto(url)
    const panel = page.getByTestId('security-settings')
    await expect(panel.getByText('Sign-in policies', { exact: true })).toBeVisible()
    await expect(page.locator('[data-role="admin"][data-zone="wan"]')).toContainText('Always required for site admins')
    await expect(page.locator('[data-user-id="1"] [data-zone="wan"]')).toContainText('Always required for site admins')
    await page.locator('[data-role-panel="user"]').getByRole('button').first().click()
    const picker = page.getByRole('button', { name: 'User — Local MFA', exact: true })
    for (const width of [1100, 540, 390, 320]) {
      await resizeViewport(page, { width, height: 1100 })
      const layout = await panel.evaluate(el => ({ width: el.clientWidth, scroll: el.scrollWidth }))
      expect(layout.scroll <= layout.width, JSON.stringify({ width, layout })).toBe(true)
      const overlaps = await panel.locator('[data-zone]').evaluateAll(rows => rows.flatMap(row => {
        const boundary = row.getBoundingClientRect()
        return [...row.querySelectorAll('button')].filter(el => {
          const box = el.getBoundingClientRect()
          return box.right > boundary.right + 1 || box.left < boundary.left - 1
        }).map(el => el.getAttribute('aria-label'))
      }))
      expect(overlaps).toEqual([])
      await picker.click()
      const list = page.getByRole('listbox', { name: 'User — Local MFA', exact: true })
      await expect(list.getByRole('option')).toHaveText(['If set up', 'Required', 'Skip MFA'])
      const box = await list.boundingBox()
      expect(box!.x).toBeGreaterThanOrEqual(0)
      expect(box!.x + box!.width).toBeLessThanOrEqual(width)
      await page.keyboard.press('Escape')
      await expect(picker).toBeFocused()
      if (width === 540 || width === 1100) {
        await page.locator('[data-role-panel="user"]').getByRole('button').first().click()
        await page.locator('[data-role-panel="admin"]').getByRole('button').first().scrollIntoViewIfNeeded()
        await page.screenshot({ path: testInfo.outputPath(`authentication-${theme}-${width}.png`) })
        await page.locator('[data-role-panel="user"]').getByRole('button').first().click()
      }
    }
    const contrast = await page.getByTestId('wan-mfa-warning').first().evaluate(el => {
      const canvas = document.createElement('canvas').getContext('2d')!
      const lum = (color: string) => {
        canvas.fillStyle = color
        canvas.fillRect(0, 0, 1, 1)
        const [r, g, b] = [...canvas.getImageData(0, 0, 1, 1).data].slice(0, 3).map(c => c / 255).map(c => c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4)
        return r! * 0.2126 + g! * 0.7152 + b! * 0.0722
      }
      const style = getComputedStyle(el)
      const a = lum(style.color), b = lum(style.backgroundColor)
      return (Math.max(a, b) + .05) / (Math.min(a, b) + .05)
    })
    expect(contrast).toBeGreaterThanOrEqual(4.5)
  })
}

test('keyboard MFA changes persist, weaker changes confirm, and failed saves roll back and retry', async ({ page, request }) => {
  await page.goto(url)
  await page.locator('[data-role-panel="user"]').getByRole('button').first().click()
  const picker = page.getByRole('button', { name: 'User — Internet MFA', exact: true })
  await picker.focus()
  await page.keyboard.press('Enter')
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('Enter')
  await expect(panelStatus()).toHaveText('Saved')
  await expect(picker).toBeFocused()
  let stored = await (await request.get('/api/settings/instance')).json()
  expect(JSON.parse(stored.values['security.mac_config']).roles.user.wan.mfa).toBe('required')
  expect(JSON.parse(stored.values['security.mac_config']).roles.admin.wan.mfa).toBe('optional')

  await picker.click()
  await page.getByRole('option', { name: 'Skip MFA', exact: true }).click()
  await expect(page.getByRole('dialog')).toContainText('Reduce protection?')
  await page.getByTestId('confirm-modal-cancel').click()
  await expect(picker).toHaveText('Required')
  let fail = true
  await page.route('**/api/settings/instance', route => {
    if (route.request().method() === 'PATCH' && fail) {
      fail = false
      return route.fulfill({ status: 503, json: { error: 'Policy write unavailable' } })
    }
    return route.continue()
  })
  await picker.click()
  await page.getByRole('option', { name: 'Skip MFA', exact: true }).click()
  await page.getByTestId('confirm-modal-confirm').click()
  await expect(page.getByTestId('security-policy-error')).toContainText('Policy write unavailable')
  await expect(picker).toHaveText('Required')
  await page.getByTestId('security-policy-retry').click()
  await expect(picker).toHaveText('Skip MFA')
  await expect(panelStatus()).toHaveText('Saved')
  await page.reload()
  await page.locator('[data-role-panel="user"]').getByRole('button').first().click()
  await expect(picker).toHaveText('Skip MFA')
  await expect(page.locator('[data-role-panel="user"]')).toContainText('MFA is skipped for internet sign-in')
  stored = await (await request.get('/api/settings/instance')).json()
  expect(JSON.parse(stored.values['security.mac_config']).roles.user.wan.mfa).toBe('exempt')
  function panelStatus() { return page.getByTestId('security-settings').getByRole('status') }
})

test('an empty stored policy displays server defaults without writing settings', async ({ page, request }) => {
  expect((await request.patch('/api/settings/instance', { data: { 'security.mac_config': '{}' } })).ok()).toBe(true)
  let writes = 0
  page.on('request', req => { if (req.method() === 'PATCH') writes++ })
  await page.goto(url)
  for (const zone of ['local', 'lan', 'wan']) await expect(page.locator(`[data-role="admin"][data-zone="${zone}"]`).getByRole('switch')).toBeChecked()
  await expect(page.getByRole('button', { name: 'Admin — Local MFA', exact: true })).toHaveText('If set up')
  await expect(page.locator('[data-role="admin"][data-zone="wan"]')).toContainText('Always required')
  await expect(page.locator('[data-role-panel="admin"]')).toContainText('2 MFA required')
  expect(writes).toBe(0)
  expect((await (await request.get('/api/settings/instance')).json()).values['security.mac_config']).toBe('{}')
})
