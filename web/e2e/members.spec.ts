/**
 * Members surface E2E — full-stack verification of the space Members tab.
 *
 * A space-admin opens /s/:space/admin/members, changes a member's per-space
 * role via the inline dropdown, and the change is confirmed via the API
 * readback (action → side effect → persistence). Mirrors permissions.spec.ts
 * (session-cookie auth helpers, the `example` scaffold space) and rbac.spec.ts
 * (invited-user creation + per-space grant).
 *
 * Auth note: the E2E harness uses sakka_session cookies, not localStorage
 * Bearer tokens. apiFetch() (from ./_helpers) carries the current worker's
 * admin session cookie against that worker's isolated server.
 */
import { test, expect } from './fixtures'
import { apiFetch } from './_helpers'

// The E2E scaffold always has an "example" space.
const SPACE_SLUG = 'example'

test.describe('Members surface', () => {
  let memberUserId = -1
  const memberUsername = `e2e_member_${Date.now()}_${process.pid}`

  test.beforeAll(async () => {
    // Create a member via the invitation system (register is rate-limited but
    // a single create is well within the window).
    // The instance invite carries a system role (admin|user) — per-space roles
    // are not valid here; the member's 'author' role on the space is the
    // separate permission grant below.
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

    // Grant the member an "author" per-space role on the example space so they
    // appear in the roster. The admin (global session) is a space-admin via
    // the dev-mode admin bypass and can manage roles here.
    const grantRes = await apiFetch(`/admin/spaces/${SPACE_SLUG}/permissions/${memberUserId}`, {
      method: 'PUT',
      body: JSON.stringify({ role: 'author' }),
    })
    if (!grantRes.ok) throw new Error(`Grant failed: ${grantRes.status} ${await grantRes.text()}`)
  })

  test.afterAll(async () => {
    await apiFetch(`/admin/spaces/${SPACE_SLUG}/permissions/${memberUserId}`, { method: 'DELETE' }).catch(() => {})
    if (memberUserId !== -1) {
      await apiFetch(`/admin/users/${memberUserId}`, { method: 'DELETE' }).catch(() => {})
    }
  })

  test('inline role change persists (UI → API readback)', async ({ page }) => {
    expect(memberUserId).toBeGreaterThan(0)

    // Open the space Members tab.
    await page.goto(`/_kanri/s/${SPACE_SLUG}/members`)
    await expect(page.getByTestId('members-title')).toContainText('Members')

    // The member's row carries a role <select> keyed by user_id. Confirm it
    // shows "author", then change it to "editor".
    const roleSelect = page.getByTestId(`role-select-${memberUserId}`)
    await expect(roleSelect).toBeVisible({ timeout: 5_000 })
    await expect(roleSelect).toHaveValue('author')
    await roleSelect.selectOption('editor')

    // The dropdown reflects the new value immediately.
    await expect(roleSelect).toHaveValue('editor')

    // Persistence: read the role back via the admin permissions endpoint.
    await expect.poll(async () => {
      const res = await apiFetch(`/admin/spaces/${SPACE_SLUG}/permissions`)
      if (!res.ok) return 'fetch-failed'
      const perms = await res.json() as Array<{ user_id: number; role: string }>
      return perms.find(p => p.user_id === memberUserId)?.role ?? 'absent'
    }, { timeout: 5_000 }).toBe('editor')
  })

  test('remove drops the member from the roster + API', async ({ page }) => {
    // Re-grant in case the previous test's user is still present at editor;
    // remove it via the UI and confirm the row + the API row are gone.
    await page.goto(`/_kanri/s/${SPACE_SLUG}/members`)
    const removeBtn = page.getByTestId(`remove-${memberUserId}`)
    await expect(removeBtn).toBeVisible({ timeout: 5_000 })
    await removeBtn.click()

    await expect(page.getByTestId(`role-select-${memberUserId}`)).toHaveCount(0, { timeout: 5_000 })

    await expect.poll(async () => {
      const res = await apiFetch(`/admin/spaces/${SPACE_SLUG}/permissions`)
      const perms = await res.json() as Array<{ user_id: number }>
      return perms.some(p => p.user_id === memberUserId)
    }, { timeout: 5_000 }).toBe(false)
  })
})

test('invite controls wrap onto a second row and stay on screen on phones', async ({ page }, testInfo) => {
  for (const width of [390, 320]) {
    await page.setViewportSize({ width, height: 844 })
    await page.goto(`/_kanri/s/${SPACE_SLUG}/members`)
    await expect(page.getByTestId('members-title')).toBeVisible()
    const box = async (testId: string) => {
      const bounds = await page.getByTestId(testId).boundingBox()
      expect(bounds, `${testId} at ${width}px`).not.toBeNull()
      return bounds!
    }
    const field = await box('invite-username')
    const role = await box('invite-role')
    const add = await box('invite-add')
    for (const [name, bounds] of [['username field', field], ['role select', role], ['Add', add]] as const) {
      expect(bounds.x, `${name} left edge at ${width}px`).toBeGreaterThanOrEqual(0)
      expect(bounds.x + bounds.width, `${name} right edge at ${width}px`).toBeLessThanOrEqual(width)
      expect(bounds.height, `${name} touch target at ${width}px`).toBeGreaterThanOrEqual(44)
    }
    expect(role.y, 'the role select starts below the username field').toBeGreaterThanOrEqual(field.y + field.height)
    expect(Math.abs(add.y - role.y), 'Add shares the role select row').toBeLessThan(1)
    await page.screenshot({ path: testInfo.outputPath(`members-invite-${width}.png`) })
  }
})
