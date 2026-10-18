import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { listSpaceInvitations, createSpaceInvitation, revokeSpaceInvitation } from './client'

describe('space invitation client fns', () => {
  beforeEach(() => {
    vi.stubGlobal('fetch', vi.fn(async (url: string, opts?: RequestInit) => {
      // Echo back the URL + method so the test can assert the path shape.
      const body = url.includes('/invitations/')
        ? null
        : { invitations: [], counts: { active: 0, used: 0, expired: 0 } }
      return {
        ok: true,
        status: url.includes('/invitations/') && opts?.method === 'DELETE' ? 204 : 200,
        json: async () => body,
        headers: new Headers(),
      } as Response
    }))
  })
  afterEach(() => vi.unstubAllGlobals())

  it('listSpaceInvitations hits the space-scoped path', async () => {
    await listSpaceInvitations('tech')
    const call = vi.mocked(fetch).mock.calls[0]![0] as string
    expect(call).toBe('/api/spaces/tech/invitations')
  })

  it('createSpaceInvitation POSTs to the space-scoped path', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => ({
      ok: true, status: 200,
      json: async () => ({ token: 't', token_hash: 'h', expires_at: 1 }),
      headers: new Headers(),
    } as Response)))
    await createSpaceInvitation('tech', { role: 'author' })
    const [url, opts] = vi.mocked(fetch).mock.calls[0]!
    expect(url).toBe('/api/spaces/tech/invitations')
    expect((opts as RequestInit).method).toBe('POST')
  })

  it('revokeSpaceInvitation DELETEs the token under the space path', async () => {
    await revokeSpaceInvitation('tech', 'abc123')
    const [url, opts] = vi.mocked(fetch).mock.calls[0]!
    expect(url).toBe('/api/spaces/tech/invitations/abc123')
    expect((opts as RequestInit).method).toBe('DELETE')
  })
})

import { listInvitations } from './client'

describe('InvitationListResponseSchema wiring', () => {
  afterEach(() => vi.unstubAllGlobals())

  it('listInvitations passes with a valid envelope', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => ({
      ok: true, status: 200,
      json: async () => ({ invitations: [], counts: { active: 0, used: 0, expired: 0 } }),
      headers: new Headers(),
    } as Response)))
    await expect(listInvitations()).resolves.toMatchObject({ invitations: [], counts: { active: 0 } })
  })

  it('listInvitations rejects when the envelope shape drifts (missing counts)', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {})
    try {
      vi.stubGlobal('fetch', vi.fn(async () => ({
        ok: true, status: 200,
        // Simulate a backend that dropped the counts field
        json: async () => ({ invitations: [] }),
        headers: new Headers(),
      } as Response)))
      await expect(listInvitations()).rejects.toThrow()
      expect(log).toHaveBeenCalledTimes(1)
      expect(log.mock.calls[0]![0]).toBe('[api] /admin/invitations response failed validation — backend shape drift?')
      const issues = log.mock.calls[0]![1] as { path: string; message: string }[]
      expect(issues.map(({ path, message }) => ({ path, message }))).toEqual([
        { path: '/counts', message: 'Expected required property' },
        { path: '/counts', message: 'Expected object' },
      ])
    } finally {
      log.mockRestore()
    }
  })
})
