import { afterEach, describe, expect, it, vi } from 'vitest'
import { effectScope, shallowRef } from 'vue'
import { flushPromises } from '@vue/test-utils'
import { contractMode } from '@/api/validate'
import { usePreviewFrame } from './usePreviewFrame'

const token = 'a'.repeat(48)
const originalContractMode = contractMode.throwOnMismatch
const scopes: ReturnType<typeof effectScope>[] = []
function setup() {
  const a = shallowRef(document.createElement('iframe'))
  const b = shallowRef(document.createElement('iframe'))
  // Model distinct frame windows without starting real iframe network requests.
  vi.spyOn(a.value, 'contentWindow', 'get').mockReturnValue(Object.create(null) as WindowProxy)
  vi.spyOn(b.value, 'contentWindow', 'get').mockReturnValue(Object.create(null) as WindowProxy)
  const scope = effectScope()
  scopes.push(scope)
  const frame = scope.run(() => usePreviewFrame({ a, b }))!
  return { a, b, scope, frame }
}
function ready(frame: HTMLIFrameElement, overrides: Partial<MessageEventInit> = {}) {
  window.dispatchEvent(new MessageEvent('message', {
    source: frame.contentWindow,
    origin: 'null',
    data: { type: 'sakka:preview-ready', channel: new URL(frame.src || 'about:blank').hash.slice(1).split('=')[1] },
    ...overrides,
  }))
}
afterEach(() => {
  scopes.splice(0).forEach(scope => scope.stop())
  contractMode.throwOnMismatch = originalContractMode
  vi.useRealTimers(); vi.unstubAllGlobals(); vi.restoreAllMocks()
})

describe('isolated preview recovery', () => {
  it('stores HTML with cookie auth and promotes only the acknowledged document', async () => {
    const { b, frame } = setup()
    const fetch = vi.fn().mockResolvedValue({ ok: true, json: async () => ({ token }) })
    vi.stubGlobal('fetch', fetch)
    const result = frame.render({ theme: 't', body: '<h1>Latest draft</h1>' })
    await flushPromises()
    expect(fetch).toHaveBeenCalledWith('/api/preview/html', expect.objectContaining({
      method: 'POST', credentials: 'include', signal: expect.any(AbortSignal),
      body: expect.stringContaining('Latest draft'),
    }))
    expect(frame.status.value).toBe('loading')
    expect(frame.frontIs.value).toBe('A')
    ready(b.value)
    expect(await result).toBe('loaded')
    expect(frame.frontIs.value).toBe('B')
  })

  it('reports HTTP errors and aborts a pending POST on disposal', async () => {
    const { frame, scope } = setup()
    const fetch = vi.fn().mockResolvedValueOnce({ ok: false, status: 503 })
      .mockImplementationOnce(() => new Promise<Response>(() => {}))
    vi.stubGlobal('fetch', fetch)
    expect(await frame.render({ theme: 't', body: '' })).toBe('failed')
    const pending = frame.render({ theme: 't', body: '' })
    const options = fetch.mock.calls[1]?.[1] as RequestInit
    expect(options.signal?.aborted).toBe(false)
    scope.stop()
    expect(await pending).toBe('superseded')
    expect(options.signal?.aborted).toBe(true)
  })

  it('does not promote an error document just because its load event fired', async () => {
    const { b, frame } = setup()
    void frame.renderToken(token)
    await flushPromises()
    b.value.dispatchEvent(new Event('load'))
    expect(frame.frontIs.value).toBe('A')
  })

  it('reports failed storage without navigating to a blob or replacing the front', async () => {
    const { b, frame } = setup()
    const createObjectURL = vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:blocked')
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new Error('offline')))
    const result = frame.render({ theme: 't', body: 'latest draft' })
    await flushPromises()
    expect(createObjectURL).not.toHaveBeenCalled()
    expect(b.value.getAttribute('src')).toBeNull()
    expect(await result).toBe('failed')
    expect(frame.status.value).toBe('error')
    expect(frame.hasPreview.value).toBe(false)
  })

  it('requires matching source, opaque origin and per-navigation channel', async () => {
    const { a, b, frame } = setup()
    const result = frame.renderToken(token)
    await flushPromises()
    ready(b.value, { origin: window.location.origin })
    ready(b.value, { source: a.value.contentWindow })
    ready(b.value, { data: { type: 'sakka:preview-ready', channel: 'old' } })
    expect(frame.frontIs.value).toBe('A')
    ready(b.value)
    expect(await result).toBe('loaded')
    expect(frame.status.value).toBe('ready')
    expect(frame.hasPreview.value).toBe(true)
    expect(frame.frontIs.value).toBe('B')
    expect(b.value.getAttribute('sandbox')).toBe('allow-scripts')
  })

  it('retains the previous frame on failure and lets a later retry replace it', async () => {
    const { a, b, frame } = setup()
    const first = frame.renderToken(token)
    await flushPromises(); ready(b.value); await first
    const previousUrl = b.value.src
    expect(await frame.renderToken(async () => { throw new Error('503') })).toBe('failed')
    expect(frame.frontIs.value).toBe('B')
    expect(frame.hasPreview.value).toBe(true)
    expect(b.value.src).toBe(previousUrl)
    const retry = frame.renderToken('b'.repeat(48))
    await flushPromises(); ready(a.value)
    expect(await retry).toBe('loaded')
    expect(frame.frontIs.value).toBe('A')
  })

  for (const throwOnMismatch of [true, false]) it.each([undefined, '', '../settings', 'a#b', 123])(`rejects malformed storage token %s (throw=${throwOnMismatch})`, async invalid => {
    contractMode.throwOnMismatch = throwOnMismatch
    const { b, frame } = setup()
    vi.spyOn(console, 'error').mockImplementation(() => {})
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ ok: true, json: async () => ({ token: invalid }) }))
    expect(await frame.render({ theme: 't', body: '' })).toBe('failed')
    expect(b.value.getAttribute('src')).toBeNull()
  })

  it('settles superseded work even when preparation ignores cancellation', async () => {
    const { b, frame } = setup()
    let resolveOld!: (value: string) => void
    let oldSignal!: AbortSignal
    const old = frame.renderToken(signal => {
      oldSignal = signal
      return new Promise(resolve => { resolveOld = resolve })
    })
    const latest = frame.renderToken(token)
    expect(await old).toBe('superseded')
    expect(oldSignal.aborted).toBe(true)
    await flushPromises(); ready(b.value)
    expect(await latest).toBe('loaded')
    resolveOld('c'.repeat(48)); await flushPromises()
    expect(b.value.src).toContain(token)
    expect(frame.status.value).toBe('ready')
  })

  it('ignores readiness from a superseded navigation in the same back frame', async () => {
    const { b, frame } = setup()
    const old = frame.renderToken(token)
    await flushPromises()
    const channel = new URL(b.value.src).hash.slice(1).split('=')[1]
    const latest = frame.renderToken('b'.repeat(48))
    expect(await old).toBe('superseded')
    await flushPromises()
    ready(b.value, { data: { type: 'sakka:preview-ready', channel } })
    expect(frame.frontIs.value).toBe('A')
    ready(b.value); expect(await latest).toBe('loaded')
  })

  it.each(['request', 'navigation'])('bounds the entire %s wait and clears resources', async stage => {
    vi.useFakeTimers()
    const { b, frame } = setup()
    const result = stage === 'request'
      ? frame.renderToken(() => new Promise<string>(() => {}))
      : frame.renderToken(token)
    await vi.advanceTimersByTimeAsync(15000)
    expect(await result).toBe('failed')
    expect(frame.status.value).toBe('error')
    ready(b.value)
    expect(frame.frontIs.value).toBe('A')
    expect(vi.getTimerCount()).toBe(0)
  })

  it('does not restart the deadline when preparation finishes', async () => {
    vi.useFakeTimers()
    const { frame } = setup()
    let complete!: (value: string) => void
    const result = frame.renderToken(() => new Promise(resolve => { complete = resolve }))
    await vi.advanceTimersByTimeAsync(10000)
    complete(token)
    await vi.advanceTimersByTimeAsync(5000)
    expect(await result).toBe('failed')
    expect(vi.getTimerCount()).toBe(0)
  })

  it('settles disposal during navigation and refuses later renders', async () => {
    const { scope, b, frame } = setup()
    const result = frame.renderToken(token)
    await flushPromises(); scope.stop()
    expect(await result).toBe('superseded')
    ready(b.value); expect(frame.frontIs.value).toBe('A')
    expect(await frame.renderToken(token)).toBe('superseded')
  })
})
