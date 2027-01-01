import { afterEach, expect, it, vi } from 'vitest'
import { preview, triggerBuild, waitForBuild } from './build'

afterEach(() => { vi.unstubAllGlobals(); vi.useRealTimers() })

function server(states: object[]) {
  const paths: string[] = []
  vi.stubGlobal('fetch', async (path: string, init: RequestInit) => {
    paths.push(`${init.method ?? 'GET'} ${path}`)
    const body = states.shift()
    if (!body) throw new Error('Unexpected extra request')
    return new Response(JSON.stringify(body), { status: init.method === 'POST' ? 202 : 200 })
  })
  return paths
}

it('waits for the accepted build and returns its final theme warnings', async () => {
  vi.useFakeTimers()
  const paths = server([
    { id: 'job-one', status: 'queued', result: null, error: null },
    { id: 'job-one', status: 'building', result: null, error: null },
    { id: 'job-one', status: 'succeeded', result: { theme_exclusions: [{ theme: 'missing', reason: 'Unavailable' }], invalid_publish_times: [], invalid_addresses: [], links_to_left_out: [], links_to_private_spaces: [] }, error: null },
  ])
  const outcome = triggerBuild()
  const result = expect(outcome).resolves.toEqual({ status: 'ok', theme_exclusions: [{ theme: 'missing', reason: 'Unavailable' }] })
  await vi.runAllTimersAsync()
  await result
  expect(paths).toEqual(['POST /api/build', 'GET /api/build/job-one', 'GET /api/build/job-one'])
})

it('rejects a failed build instead of treating HTTP acceptance as success', async () => {
  vi.useFakeTimers()
  server([
    { id: 'job-two', status: 'queued', result: null, error: null },
    { id: 'job-two', status: 'failed', result: null, error: 'Build failed. Check the server logs.' },
  ])
  const result = expect(triggerBuild()).rejects.toThrow('Build failed. Check the server logs.')
  await vi.runAllTimersAsync()
  await result
})

it('reports a lost status after restart without submitting another rebuild', async () => {
  vi.useFakeTimers()
  let calls = 0
  vi.stubGlobal('fetch', async () => {
    calls++
    return new Response(JSON.stringify(calls === 1
      ? { id: 'previous-process', status: 'queued', result: null, error: null }
      : { error: 'Build status is unavailable. The server may have restarted.' }), { status: calls === 1 ? 202 : 404 })
  })
  const result = expect(triggerBuild()).rejects.toThrow('Build status is unavailable')
  await vi.runAllTimersAsync()
  await result
  expect(calls).toBe(2)
})

it('waits for a build the server already started without submitting another', async () => {
  vi.useFakeTimers()
  const paths = server([
    { id: 'job-three', status: 'building', result: null, error: null },
    { id: 'job-three', status: 'succeeded', result: { theme_exclusions: [], invalid_publish_times: [], invalid_addresses: [], links_to_left_out: [], links_to_private_spaces: [] }, error: null },
  ])
  const result = expect(waitForBuild('job-three')).resolves.toEqual({ status: 'ok', theme_exclusions: [] })
  await vi.runAllTimersAsync()
  await result
  expect(paths).toEqual(['GET /api/build/job-three', 'GET /api/build/job-three'])
})

it('keeps every field of a preview the server sends', async () => {
  const result = { html: '<p>Hello</p>', media_bases: ['https://cdn.example/files', '/media'] }
  server([result])
  await expect(preview({ body: 'Hello' })).resolves.toEqual(result)
})
