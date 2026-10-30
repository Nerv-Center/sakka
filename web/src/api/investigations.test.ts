import { afterEach, expect, it, vi } from 'vitest'
import {
  prepareInvestigation, createInvestigation, listInvestigations, getInvestigation,
  endInvestigation, getInvestigationPost, getInvestigationFile, listSpaceInvestigations,
} from './investigations'

afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks() })

const reference = { kind: 'post', space: 'vault', category: 'general', slug: 'secret' } as const
const record = {
  id: 'grant-id', actor_user_id: 1, actor_name: 'investigator', reference,
  canonical_reference: 'https://example.test/blogs/vault/general/secret/',
  reason: 'Report 817: review the reported item', created_at: 100, expires_at: 3700,
  ended_at: null, status: 'active', views: 0, server_now: 101,
}
const json = (value: unknown) => new Response(JSON.stringify(value), { headers: { 'content-type': 'application/json' } })

it('keeps prepare, confirmation, history and ending under the dedicated API', async () => {
  const prepared = { reference, canonical_reference: record.canonical_reference, expires_at: 3700, server_now: 100 }
  const fetch = vi.fn().mockResolvedValueOnce(json(prepared)).mockResolvedValueOnce(json(record))
    .mockResolvedValueOnce(json({ grants: [record], server_now: 101 })).mockResolvedValueOnce(json(record))
    .mockResolvedValueOnce(new Response(null, { status: 204 }))
  vi.stubGlobal('fetch', fetch)
  const controller = new AbortController()
  expect(await prepareInvestigation(record.canonical_reference, controller.signal)).toEqual(prepared)
  expect(await createInvestigation({ url: prepared.canonical_reference, reason: record.reason, expires_at: prepared.expires_at })).toEqual(record)
  expect((await listInvestigations({ limit: 20, offset: 20 })).grants).toEqual([record])
  await getInvestigation('grant/id')
  await endInvestigation('grant/id')
  expect(fetch.mock.calls.map(call => call[0])).toEqual([
    '/api/admin/investigations/prepare', '/api/admin/investigations',
    '/api/admin/investigations?limit=20&offset=20', '/api/admin/investigations/grant%2Fid',
    '/api/admin/investigations/grant%2Fid/end',
  ])
  expect(fetch.mock.calls[0]![1].signal).toBe(controller.signal)
  expect(fetch.mock.calls[0]![1].credentials).toBe('include')
  expect(JSON.parse(fetch.mock.calls[1]![1].body)).toEqual({ url: prepared.canonical_reference, reason: record.reason, expires_at: 3700 })
  expect(fetch.mock.calls[4]![1].method).toBe('POST')
})

it('keeps post text and original bytes in their respective response contracts', async () => {
  const post = { title: 'Reported item', date: '2026-10-26', body: 'Original text', reference }
  const fetch = vi.fn().mockResolvedValueOnce(json(post))
    .mockResolvedValueOnce(new Response('original file', { headers: { 'content-type': 'image/svg+xml' } }))
  vi.stubGlobal('fetch', fetch)
  expect(await getInvestigationPost('g')).toEqual(post)
  const controller = new AbortController()
  const file = await getInvestigationFile('g', controller.signal)
  expect(file.contentType).toBe('image/svg+xml')
  expect(await file.blob.text()).toBe('original file')
  expect(fetch.mock.calls[1]![0]).toBe('/api/admin/investigations/g/content')
  expect(fetch.mock.calls[1]![1].signal).toBe(controller.signal)
})

it('preserves an ended-access status and validates space activity without active totals', async () => {
  const fetch = vi.fn().mockResolvedValueOnce(new Response(JSON.stringify({ error: 'Access ended' }), { status: 410 }))
    .mockResolvedValueOnce(json({ grants: [{ ...record, status: 'revoked', ended_at: 200 }], server_now: 201 }))
  vi.stubGlobal('fetch', fetch)
  await expect(getInvestigationFile('ended')).rejects.toMatchObject({ status: 410, message: 'Access ended' })
  const activity = await listSpaceInvestigations('private/name', { limit: 20, offset: 0 })
  expect(activity.grants[0]!.status).toBe('revoked')
  expect(activity).not.toHaveProperty('total')
  expect(fetch.mock.calls[1]![0]).toBe('/api/spaces/private%2Fname/investigations?limit=20&offset=0')
})
