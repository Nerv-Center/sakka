import { afterEach, expect, it, vi } from 'vitest'
import { getUserList } from './users'

afterEach(() => vi.unstubAllGlobals())

it('getUserList returns the users with the site default allowance', async () => {
  const body = {
    users: [{
      id: 2,
      username: 'mira',
      role: 'user',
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
})
