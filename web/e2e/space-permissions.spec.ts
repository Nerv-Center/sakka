import { test as base, expect, type Page } from './fixtures'
import { resizeViewport } from './_helpers'

const url = '/_kanri/admin/settings/space-permissions'

async function selectExampleSpace(page: Page) {
  const selector = page.locator('#policy-space')
  await selector.getByRole('button', { name: 'Space', exact: true }).click()
  await selector.getByRole('option', { name: 'Example', exact: true }).click()
}

const invitePolicyUrl = '/api/admin/spaces/example/invite-policy'
const customizationPolicyUrl = '/api/admin/spaces/example/customization-policy'

const test = base.extend<{ exampleSpacePolicies: void }>({
  exampleSpacePolicies: [async ({ request }, use) => {
    const invitePolicy = await request.get(invitePolicyUrl)
    const customizationPolicy = await request.get(customizationPolicyUrl)
    await expect(invitePolicy).toBeOK()
    await expect(customizationPolicy).toBeOK()
    const { role_ceiling } = await invitePolicy.json()
    const { allow_space_admins } = await customizationPolicy.json()

    try {
      await expect(await request.put(invitePolicyUrl, { data: { role_ceiling: 'editor' } })).toBeOK()
      await expect(await request.put(customizationPolicyUrl, { data: { allow_space_admins: true } })).toBeOK()
      await use()
    } finally {
      try {
        await expect(await request.put(invitePolicyUrl, { data: { role_ceiling } })).toBeOK()
        const restoredInvitePolicy = await request.get(invitePolicyUrl)
        await expect(restoredInvitePolicy).toBeOK()
        expect(await restoredInvitePolicy.json()).toMatchObject({ role_ceiling })
      } finally {
        await expect(await request.put(customizationPolicyUrl, { data: { allow_space_admins } })).toBeOK()
        const restoredCustomizationPolicy = await request.get(customizationPolicyUrl)
        await expect(restoredCustomizationPolicy).toBeOK()
        expect(await restoredCustomizationPolicy.json()).toMatchObject({ allow_space_admins })
      }
    }
  }, { auto: true }],
})

for (const theme of ['dark', 'light'] as const) {
  test(`space role guide and shared dropdown fit narrow screens in ${theme}`, async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' })
    await page.goto(url)
    await selectExampleSpace(page)
    await expect(page.getByTestId('space-role-guide').locator('dt')).toHaveText(['Reader', 'Author', 'Editor', 'Space admin'])
    await expect(page.getByTestId('space-role-guide')).toContainText('Manage members and space settings.')
    await expect(page.locator('[data-setting-id="space-role-ceiling"]')).toContainText('Can assign: Reader, Author, Editor.')
    const picker = page.getByRole('button', { name: 'Highest assignable role', exact: true })

    for (const width of [1100, 540, 390, 320]) {
      await resizeViewport(page, { width, height: 1100 })
      const panel = page.getByTestId('space-permissions-settings')
      const layout = await panel.evaluate(el => {
        const bounds = el.getBoundingClientRect()
        return { width: el.clientWidth, scroll: el.scrollWidth, overflowing: [...el.querySelectorAll('*')].filter(child => child.getBoundingClientRect().right > bounds.right + 1).slice(0, 8).map(child => ({ tag: child.tagName, class: child.className, width: child.getBoundingClientRect().width })) }
      })
      expect(layout.scroll <= layout.width, JSON.stringify({ viewport: width, layout })).toBe(true)
      await picker.click()
      const list = page.getByRole('listbox', { name: 'Highest assignable role', exact: true })
      await expect(list.getByRole('option')).toHaveText(['Reader', 'Author', 'Editor', 'Space admin'])
      const bounds = await list.boundingBox()
      expect(bounds!.x).toBeGreaterThanOrEqual(0)
      expect(bounds!.x + bounds!.width).toBeLessThanOrEqual(width)
      await page.keyboard.press('Escape')
      await expect(picker).toBeFocused()
      if (width === 540 || width === 1100) {
        await page.getByTestId('space-permissions-settings').screenshot({ path: testInfo.outputPath(`space-permissions-${theme}-${width}.png`) })
      }
    }
    const contrast = await page.getByTestId('space-role-guide').locator('dd').first().evaluate(el => {
      const canvas = document.createElement('canvas').getContext('2d')!
      const lum = (color: string) => {
        canvas.fillStyle = color
        canvas.fillRect(0, 0, 1, 1)
        const [r, g, b] = [...canvas.getImageData(0, 0, 1, 1).data].slice(0, 3).map(c => c / 255).map(c => c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4)
        return r! * 0.2126 + g! * 0.7152 + b! * 0.0722
      }
      const fg = lum(getComputedStyle(el).color)
      const bg = lum(getComputedStyle(el.closest('.bg-admin-surface')!).backgroundColor)
      return (Math.max(fg, bg) + 0.05) / (Math.min(fg, bg) + 0.05)
    })
    expect(contrast).toBeGreaterThanOrEqual(4.5)
  })
}

test('keyboard role selection persists, Undo restores it, and rejected writes can retry', async ({ page, request }) => {
  await page.goto(url)
  await selectExampleSpace(page)
  const row = page.locator('[data-setting-id="space-role-ceiling"]')
  const picker = row.getByRole('button', { name: 'Highest assignable role', exact: true })
  await picker.focus()
  await page.keyboard.press('Enter')
  await page.keyboard.press('Home')
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('Enter')
  await expect(row).toHaveAttribute('data-state', 'saved')
  await expect(picker).toBeFocused()
  await expect(page.locator('[data-setting-id="space-role-ceiling"]')).toContainText('Can assign: Reader, Author.')
  expect((await (await request.get('/api/admin/spaces/example/invite-policy')).json()).role_ceiling).toBe('author')
  const undoSaved = page.waitForResponse(response =>
    response.url().endsWith('/api/admin/spaces/example/invite-policy') && response.request().method() === 'PUT')
  await row.getByRole('button', { name: 'Undo', exact: true }).click()
  expect((await undoSaved).ok()).toBe(true)
  await expect(row).toHaveAttribute('data-state', 'saved')
  await expect(picker).toHaveText('Editor')
  expect((await (await request.get('/api/admin/spaces/example/invite-policy')).json()).role_ceiling).toBe('editor')

  let fail = true
  await page.route('**/api/admin/spaces/example/invite-policy', async route => {
    if (route.request().method() === 'PUT' && fail) {
      fail = false
      return route.fulfill({ status: 503, json: { error: 'Role policy unavailable' } })
    }
    return route.continue()
  })
  await picker.click()
  await page.getByRole('option', { name: 'Reader', exact: true }).click()
  await expect(row).toContainText('Role policy unavailable')
  await expect(picker).toHaveText('Editor')
  await expect(page.locator('[data-setting-id="space-role-ceiling"]')).toContainText('Can assign: Reader, Author, Editor.')
  await row.getByRole('button', { name: 'Retry', exact: true }).click()
  await expect(row).toHaveAttribute('data-state', 'saved')
  await expect(picker).toHaveText('Reader')
  await page.reload()
  await selectExampleSpace(page)
  await expect(picker).toHaveText('Reader')
})

test('switching spaces loads the correct policy and writes only to that space', async ({ page, request }) => {
  const name = `Private policy ${Date.now()}`
  const created = await request.post('/api/spaces', { data: { name, space_type: 'blog', visibility: 'private' } })
  expect(created.ok()).toBe(true)
  const { slug } = await created.json()
  expect((await request.put(`/api/admin/spaces/${slug}/invite-policy`, { data: { role_ceiling: 'reader' } })).ok()).toBe(true)
  expect((await request.put(`/api/admin/spaces/${slug}/customization-policy`, { data: { allow_space_admins: false } })).ok()).toBe(true)
  await page.goto(url)
  await selectExampleSpace(page)
  await page.locator('#policy-space').getByRole('button', { name: 'Space', exact: true }).click()
  await page.getByRole('option', { name, exact: true }).click()
  const picker = page.getByRole('button', { name: 'Highest assignable role', exact: true })
  await expect(picker).toHaveText('Reader')
  const toggle = page.getByRole('switch', { name: 'Allow space admins to customize', exact: true })
  await expect(toggle).not.toBeChecked()
  await expect(page.locator('[data-setting-id="allow-space-customization"]')).toContainText('Only site admins can customize.')
  await toggle.click()
  await expect(page.locator('[data-setting-id="allow-space-customization"]')).toHaveAttribute('data-state', 'saved')
  await expect(page.locator('[data-setting-id="allow-space-customization"]')).toContainText('Space admins can customize.')
  await picker.click()
  await page.getByRole('option', { name: 'Author', exact: true }).click()
  await expect(page.locator('[data-setting-id="space-role-ceiling"]')).toHaveAttribute('data-state', 'saved')
  expect((await (await request.get(`/api/admin/spaces/${slug}/invite-policy`)).json()).role_ceiling).toBe('author')
  expect((await (await request.get('/api/admin/spaces/example/invite-policy')).json()).role_ceiling).toBe('editor')
  expect((await (await request.get(`/api/admin/spaces/${slug}/customization-policy`)).json()).allow_space_admins).toBe(true)
})
