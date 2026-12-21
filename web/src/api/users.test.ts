import { afterEach, expect, it, vi } from 'vitest'
import { getUserList, setUserDisabled, updateUserRole } from './users'

afterEach(() => vi.unstubAllGlobals())

it('getUserList returns the users with the site default allowance', async () => {
  const body = {
    users: [{
      id: 2,
      username: 'mira',
      role: 'user',
      disabled: true,
      can_change_access: true,
      providers: [],
      created_at: 1_760_000_000,
      updated_at: 1_760_000_000,
      upload_used_bytes: 0,
      upload_allowance: { kind: 'default', bytes: null },
    }],
    total: 1,
    default_upload_allowance_bytes: 2147483648,
  }
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify(body)))
  vi.stubGlobal('fetch', fetch)
  const res = await getUserList()
  expect(fetch.mock.calls[0]![0]).toContain('/admin/users')
  expect(res.default_upload_allowance_bytes).toBe(2147483648)
  expect(res.users.map(u => u.username)).toEqual(['mira'])
  expect(res.users[0]).toMatchObject({ disabled: true, can_change_access: true })
})

it('updateUserRole returns the account access fields', async () => {
  const body = {
    id: 2,
    username: 'mira',
    role: 'admin',
    disabled: true,
    can_change_access: false,
    providers: [],
    created_at: 1_760_000_000,
    updated_at: 1_760_000_000,
    upload_used_bytes: 0,
    upload_allowance: { kind: 'default', bytes: null },
  }
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify(body))))
  await expect(updateUserRole(2, 'admin')).resolves.toMatchObject({
    disabled: true,
    can_change_access: false,
  })
})

it.each([true, false])('setUserDisabled sends and returns disabled=%s', async (disabled) => {
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify({ id: 2, disabled })))
  vi.stubGlobal('fetch', fetch)

  await expect(setUserDisabled(2, disabled)).resolves.toEqual({ id: 2, disabled })
  expect(fetch.mock.calls[0]![0]).toMatch(/\/admin\/users\/2\/access$/)
  expect(fetch.mock.calls[0]![1]).toMatchObject({
    method: 'PATCH',
    body: JSON.stringify({ disabled }),
  })
})

it('setUserDisabled rejects a response missing the saved state', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ id: 2 }))))
  await expect(setUserDisabled(2, true)).rejects.toThrow('The server sent a response this page could not read.')
})
