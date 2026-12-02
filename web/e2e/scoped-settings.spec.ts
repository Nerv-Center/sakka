import { test, expect, workerServer } from './fixtures'

test('three areas, one sidebar, field search, legacy field links and Custom bot mode', async ({ page }, testInfo) => {
  await page.goto('/_kanri/admin/settings/general#site.title')
  await expect(page).toHaveURL(/settings\/identity#site.title$/)
  await expect(page.locator('.kanri-tab')).toHaveText(['Manage', 'Customize', 'Settings'])
  await expect(page.getByTestId('kanri-tab-customize')).toHaveClass(/on/)
  await expect(page.locator('.kanri-subnav')).toHaveCount(1)
  await expect(page.getByRole('main').locator('nav')).toHaveCount(0)
  await expect(page.locator('[data-setting-id="site.title"]')).toBeVisible()
  await page.keyboard.press('/')
  await expect(page.getByTestId('kanri-launcher-input')).toBeFocused()
  await page.getByTestId('kanri-launcher-input').fill('Bot protection')
  await page.getByRole('dialog').getByRole('option').filter({ hasText: 'Bot protection' }).first().click()
  await expect(page).toHaveURL(/settings\/bot-protection/)
  await expect(page.getByTestId('kanri-tab-admin')).toHaveClass(/on/)
  await expect(page.getByRole('radio', { name: /Custom/ })).toBeVisible()
  await page.screenshot({ path: testInfo.outputPath('instance-settings.png'), fullPage: true })
  await page.goto('/_kanri/s/example/portal')
  await expect(page.getByTestId('kanri-tab-customize')).toHaveClass(/on/)
  await page.getByTestId('kanri-tab-manage').focus()
  await page.keyboard.press('Enter')
  await expect(page.getByTestId('kanri-view-write')).toBeVisible()
  await page.getByTestId('kanri-tab-admin').click()
  await expect(page.getByTestId('kanri-view-members')).toBeVisible()
  await expect(page.getByTestId('kanri-view-portal')).toHaveCount(0)
})

test('instance policy locks a live space-admin editor while preserving drafts and other settings', async ({ page, request, browser }, testInfo) => {
  const username = `scopeadmin-${Date.now()}`
  const password = 'scoped-settings-test-password'
  const created = await request.post('/api/spaces', { data: { name: `Delegated space ${Date.now()}`, space_type: 'blog', visibility: 'public' } })
  expect(created.ok()).toBe(true)
  const { slug, name: spaceName } = await created.json()
  const invite = await (await request.post('/api/admin/invitations', { data: { role: 'user' } })).json()
  const registration = await fetch(`${workerServer().baseURL}/api/auth/register`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ username, password, invitation_token: invite.token }) })
  expect(registration.ok).toBe(true)
  const user = (await registration.json()).user
  expect((await request.put(`/api/admin/spaces/${slug}/invite-policy`, { data: { role_ceiling: 'space-admin' } })).ok()).toBe(true)
  expect((await request.put(`/api/admin/spaces/${slug}/permissions/${user.id}`, { data: { role: 'space-admin' } })).ok()).toBe(true)
  const member = await browser.newContext({ baseURL: workerServer().baseURL })
  try {
    expect((await member.request.post('/api/auth/login', { data: { username, password } })).ok()).toBe(true)
    const editor = await member.newPage()
    const errors: string[] = []
    editor.on('pageerror', error => errors.push(error.message))
    await editor.goto(`/_kanri/s/${slug}/customize`)
    const name = editor.locator('[data-setting-id="name"] input')
    await expect(name).toBeEnabled()
    await name.fill('Keep this draft')

    // Use the actual instance control to revoke customization in the other session.
    await page.goto('/_kanri/admin/settings/space-permissions')
    await page.locator('#policy-space .select-trigger').click()
    await page.locator('#policy-space').getByText(spaceName, { exact: true }).last().click()
    const toggle = page.locator('[data-setting-id="allow-space-customization"] [role="switch"]')
    await expect(toggle).toBeChecked()
    await toggle.click()
    await expect(toggle).not.toBeChecked()
    const denied = editor.waitForResponse(response => response.request().method() === 'PATCH' && response.url().includes('/settings/space/'))
    await name.press('Enter')
    expect((await denied).status()).toBe(403)
    await expect(editor.getByTestId('customization-locked')).toBeVisible()
    await expect(name).toHaveValue('Keep this draft')
    await expect(name).toBeDisabled()
    const stored = await (await request.get(`/api/settings/space/${slug}`)).json()
    expect(stored.values.name).toBe(spaceName)
    expect((await member.request.patch(`/api/settings/space/${slug}`, { data: { theme: null, default_visibility: 'unlisted' } })).status()).toBe(403)
    expect((await member.request.put(`/api/admin/spaces/${slug}/customization-policy`, { data: { allow_space_admins: true } })).status()).toBe(403)
    await editor.screenshot({ path: testInfo.outputPath('locked-space-customize.png'), fullPage: true })

    await editor.getByTestId('kanri-tab-admin').click()
    const visibility = editor.locator('[data-setting-id="visibility"]').getByRole('radio', { name: 'Unlisted', exact: true })
    await visibility.click()
    await expect(visibility).toBeChecked()
    await editor.goto(`/_kanri/s/${slug}/portal`)
    await expect(editor.getByTestId('portal-locked')).toHaveText('Customization is managed by the instance administrator.')
    await expect(editor.getByText('You need space-admin access to edit the landing page.')).toHaveCount(0)
    await expect(editor.getByTestId('save-draft')).toHaveCount(0)
    await expect(editor.getByRole('button', { name: 'Add section', exact: true })).toHaveCount(0)
    expect((await member.request.get(`/api/spaces/${slug}/portal/editor`)).status()).toBe(403)
    await toggle.click()
    await expect(toggle).toBeChecked()
    await editor.goto(`/_kanri/s/${slug}/customize`)
    await expect(name).toBeEnabled()
    await name.fill('Allowed again')
    await name.press('Enter')
    await expect(editor.locator('[data-setting-id="name"]')).toHaveAttribute('data-state', 'saved')
    expect(errors).toEqual([])
  } finally { await member.close() }
})

test('new customization and delegation surfaces fit 320px in both color modes', async ({ page }, testInfo) => {
  const routes = ['/admin/settings/identity', '/admin/settings/appearance', '/admin/settings/space-permissions', '/s/example/customize']
  await page.setViewportSize({ width: 320, height: 900 })
  for (const colorScheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme })
    for (const route of routes) {
      await page.goto(`/_kanri${route}`)
      await expect(page.locator('main [data-setting-id]').first()).toBeVisible()
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), route).toBe(true)
      const clippedTabs = await page.locator('.kanri-tab').evaluateAll(tabs => tabs.filter(tab => {
        const rect = tab.getBoundingClientRect()
        return rect.left < 0 || rect.right > window.innerWidth
      }).map(tab => tab.textContent))
      expect(clippedTabs, 'all three areas remain visible at 320px').toEqual([])
      const activeView = page.locator('.kanri-subnav [aria-current="page"]')
      await expect.poll(async () => activeView.evaluate(element => {
        const bounds = element.getBoundingClientRect()
        const parent = element.closest('nav')!.getBoundingClientRect()
        return bounds.left >= parent.left - 1 && bounds.right <= parent.right + 1
      }), { message: 'the active category scrolls into view' }).toBe(true)
      await page.screenshot({ path: testInfo.outputPath(`${route.replaceAll('/', '-')}-${colorScheme}-320.png`), fullPage: true, animations: 'disabled' })
    }
  }
})


test('one palette supports keyboard navigation, field highlights and normal typing', async ({ page }, testInfo) => {
  await page.goto('/_kanri/admin/dashboard')
  const trigger = page.getByTestId('kanri-jump')
  const input = page.getByTestId('kanri-launcher-input')
  await expect(trigger).toHaveAccessibleName('Search…')
  await trigger.focus()
  await page.keyboard.press('Control+k')
  await expect(input).toBeFocused()
  await page.keyboard.press('Tab')
  await expect(page.getByRole('dialog').getByRole('button', { name: 'Close', exact: true })).toBeFocused()
  // Tab never reaches the page behind the modal. After the last control
  // Chromium hands focus to the browser chrome, leaving the body active.
  await page.keyboard.press('Tab')
  expect(await page.getByRole('dialog').evaluate(el => {
    const active = document.activeElement
    return active === document.body || el.contains(active)
  })).toBe(true)
  await page.getByRole('dialog').getByRole('button', { name: 'Close', exact: true }).focus()
  await page.keyboard.press('Shift+Tab')
  await expect(input).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await expect(trigger).toBeFocused()

  await page.keyboard.press('/')
  await expect(input).toBeFocused()
  await input.fill('base url')
  await expect(page.getByRole('dialog').getByRole('option').first()).toContainText('Base URL')
  await expect(page.getByRole('dialog').getByRole('option').first()).toContainText('Instance › Settings › General')
  await input.press('Enter')
  await expect(page).toHaveURL(/settings\/general#base_url$/)
  await expect(page.locator('[data-setting-id="base_url"]')).toHaveClass(/setting-highlight/)
  await expect(page.locator('.kanri-head input')).toHaveCount(0)
  await page.screenshot({ path: testInfo.outputPath('one-search-header.png'), fullPage: true })

  // A slash inside a field must remain ordinary text, without opening search.
  const baseUrl = page.locator('[data-setting-id="base_url"] input')
  const original = await baseUrl.inputValue()
  await baseUrl.focus()
  await baseUrl.press('End')
  await baseUrl.press('/')
  await expect(baseUrl).toHaveValue(original + '/')
  await expect(input).toHaveCount(0)
  await baseUrl.press('Escape')

  await page.goto('/_kanri/s/example/customize')
  await trigger.click()
  await input.fill('theme')
  await expect(page.getByRole('dialog').getByRole('option').first()).toContainText('Example › Customize')
  await page.screenshot({ path: testInfo.outputPath('unified-search-results.png') })
  await input.press('ArrowDown')
  await expect(page.getByRole('dialog').getByRole('option').nth(1)).toHaveAttribute('aria-selected', 'true')
  await input.press('ArrowUp')
  await input.press('Enter')
  await expect(page).toHaveURL(/s\/example\/customize#theme$/)
  await expect(page.locator('[data-setting-id="theme"]')).toHaveClass(/setting-highlight/)
  await trigger.click()
  await input.fill('portal sections')
  await input.press('Enter')
  await expect(page).toHaveURL(/s\/example\/portal#sections$/)
  await expect(page.getByTestId('space-portal')).toHaveClass(/setting-highlight/)
})

test('search fits a narrow screen in both color modes', async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 320, height: 740 })
  for (const colorScheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme })
    await page.goto('/_kanri/admin/settings/appearance')
    await page.getByTestId('kanri-jump').click()
    await page.getByTestId('kanri-launcher-input').fill('theme')
    await expect(page.getByRole('dialog').getByRole('option').first()).toBeVisible()
    const dialog = page.getByRole('dialog')
    expect(await dialog.evaluate(element => {
      const bounds = element.getBoundingClientRect()
      return bounds.left >= 0 && bounds.right <= window.innerWidth && element.scrollWidth <= element.clientWidth
    })).toBe(true)
    await page.screenshot({ path: testInfo.outputPath(`unified-search-${colorScheme}-320.png`) })
  }
})
