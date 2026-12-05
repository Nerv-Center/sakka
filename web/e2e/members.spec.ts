/**
 * Members surface E2E — full-stack verification of the space Members tab.
 *
 * A space-admin opens /s/:space/admin/members, adds a member through the Add
 * member dialog, changes the member's per-space role through the shared role
 * select, and removes the member; each step is read back after a reload and
 * through the API (action → side effect → persistence). Mirrors
 * permissions.spec.ts (session-cookie auth helpers, the `example` scaffold
 * space) and rbac.spec.ts (invited-user creation + per-space grant).
 *
 * Auth note: the E2E harness uses sakka_session cookies, not localStorage
 * Bearer tokens. apiFetch() (from ./_helpers) carries the current worker's
 * admin session cookie against that worker's isolated server.
 */
import { test, expect, type Page } from './fixtures'
import { apiFetch, seedSpaceRole } from './_helpers'

// The E2E scaffold always has an "example" space.
const SPACE_SLUG = 'example'

async function spaceRole(userId: number): Promise<string> {
  const res = await apiFetch(`/admin/spaces/${SPACE_SLUG}/permissions`)
  if (!res.ok) return 'fetch-failed'
  const perms = await res.json() as Array<{ user_id: number; role: string }>
  return perms.find(p => p.user_id === userId)?.role ?? 'absent'
}

async function openMembers(page: Page) {
  await page.goto(`/_kanri/s/${SPACE_SLUG}/members`)
  await expect(page.getByRole('heading', { level: 1, name: 'Members' })).toBeVisible()
}

test.describe('Members surface', () => {
  // One member goes through add → role change → remove, in that order.
  test.describe.configure({ mode: 'serial' })

  let memberUserId = -1
  const memberUsername = `e2e_member_${Date.now()}_${process.pid}`

  test.beforeAll(async () => {
    // Create a user via the invitation system (register is rate-limited but
    // a single create is well within the window). The instance invite carries
    // a system role (admin|user); the per-space role comes from the Add member
    // dialog below.
    const email = `member-test-${Date.now()}@example.com`
    const invRes = await apiFetch('/admin/invitations', {
      method: 'POST',
      body: JSON.stringify({ email, role: 'user' }),
    })
    if (!invRes.ok) throw new Error(`Invitation failed: ${invRes.status} ${await invRes.text()}`)
    const { token } = await invRes.json() as { token: string }

    const regRes = await apiFetch('/auth/register', {
      method: 'POST',
      body: JSON.stringify({ username: memberUsername, password: 'test_password_123', invitation_token: token }),
    })
    if (!regRes.ok) throw new Error(`Registration failed: ${regRes.status} ${await regRes.text()}`)
    const { user } = await regRes.json() as { user: { id: number } }
    memberUserId = user.id
  })

  test.afterAll(async () => {
    await apiFetch(`/admin/spaces/${SPACE_SLUG}/permissions/${memberUserId}`, { method: 'DELETE' }).catch(() => {})
    if (memberUserId !== -1) {
      await apiFetch(`/admin/users/${memberUserId}`, { method: 'DELETE' }).catch(() => {})
    }
  })

  test('Add member dialog adds the user; the member is listed after a reload', async ({ page }) => {
    expect(memberUserId).toBeGreaterThan(0)
    await openMembers(page)

    await page.getByRole('button', { name: 'Add member' }).click()
    const dialog = page.getByRole('dialog', { name: 'Add member' })
    await expect(dialog).toBeVisible()
    await expect(page.getByTestId('invite-add')).toBeDisabled()
    await page.getByTestId('invite-username').fill(memberUsername)
    await expect(page.getByTestId('invite-role').getByRole('combobox')).toHaveText('Author')
    await page.getByTestId('invite-add').click()
    await expect(dialog).toBeHidden()

    await page.reload()
    await expect(page.getByTestId('members-roster')).toContainText(memberUsername)
    await expect(page.getByTestId(`role-select-${memberUserId}`).getByRole('combobox')).toHaveText('Author')
    await expect.poll(() => spaceRole(memberUserId), { timeout: 5_000 }).toBe('author')
  })

  test('role change through the role select persists after a reload', async ({ page }) => {
    await openMembers(page)

    const roleSelect = page.getByTestId(`role-select-${memberUserId}`)
    const trigger = roleSelect.getByRole('combobox')
    await expect(trigger).toHaveText('Author', { timeout: 5_000 })
    await trigger.click()
    await roleSelect.getByRole('option', { name: 'Editor' }).click()
    await expect(trigger).toHaveText('Editor')

    await expect.poll(() => spaceRole(memberUserId), { timeout: 5_000 }).toBe('editor')
    await page.reload()
    await expect(page.getByTestId(`role-select-${memberUserId}`).getByRole('combobox')).toHaveText('Editor')
  })

  test('remove drops the member from the roster + API', async ({ page }) => {
    await openMembers(page)
    const removeBtn = page.getByTestId(`remove-${memberUserId}`)
    await expect(removeBtn).toBeVisible({ timeout: 5_000 })
    await removeBtn.click()

    await expect(page.getByTestId(`role-select-${memberUserId}`)).toHaveCount(0, { timeout: 5_000 })
    await expect.poll(() => spaceRole(memberUserId), { timeout: 5_000 }).toBe('absent')
  })
})

test('the signed-in admin is listed, marked You, with no role select or Remove', async ({ page }) => {
  const me = await (await apiFetch('/auth/me')).json() as { id: number; username: string }
  const ownRole = await spaceRole(me.id)
  if (ownRole === 'fetch-failed') throw new Error(`GET /admin/spaces/${SPACE_SLUG}/permissions failed`)
  const wasMember = ownRole !== 'absent'
  if (!wasMember) {
    const res = await seedSpaceRole(me.id, 'space-admin')
    if (!res.ok) throw new Error(`Grant failed: ${res.status} ${await res.text()}`)
  }
  try {
    await openMembers(page)
    const ownRow = page.getByTestId('members-roster').getByRole('row').filter({ hasText: me.username })
    await expect(ownRow).toContainText('You')
    await expect(page.getByTestId(`role-select-${me.id}`)).toHaveCount(0)
    await expect(page.getByTestId(`remove-${me.id}`)).toHaveCount(0)
  } finally {
    if (!wasMember) await apiFetch(`/admin/spaces/${SPACE_SLUG}/permissions/${me.id}`, { method: 'DELETE' })
  }
})

test('the Add member dialog stays on screen on phones', async ({ page }, testInfo) => {
  for (const width of [390, 320]) {
    await page.setViewportSize({ width, height: 844 })
    await openMembers(page)
    await page.getByRole('button', { name: 'Add member' }).click()
    for (const testId of ['invite-username', 'invite-role', 'invite-add']) {
      const bounds = await page.getByTestId(testId).boundingBox()
      expect(bounds, `${testId} at ${width}px`).not.toBeNull()
      expect(bounds!.x, `${testId} left edge at ${width}px`).toBeGreaterThanOrEqual(0)
      expect(bounds!.x + bounds!.width, `${testId} right edge at ${width}px`).toBeLessThanOrEqual(width)
      // Layout sizes are whole 1/64 px units; the box is single precision and can read 43.99997.
      expect(Math.round(bounds!.height * 64) / 64, `${testId} touch target at ${width}px`).toBeGreaterThanOrEqual(44)
    }
    await page.screenshot({ path: testInfo.outputPath(`members-add-${width}.png`) })
    await page.keyboard.press('Escape')
  }
})

test('the members list starts at the page title\'s left edge', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await openMembers(page)
  const title = page.getByRole('heading', { level: 1, name: 'Members' })
  const table = page.getByTestId('members-roster').getByRole('table')
  await expect(table).toBeVisible()
  const [titleBox, tableBox] = [(await title.boundingBox())!, (await table.boundingBox())!]
  expect(Math.abs(tableBox.x - titleBox.x)).toBeLessThanOrEqual(1)
})
