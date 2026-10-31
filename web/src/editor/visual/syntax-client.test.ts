import { afterEach, describe, expect, it, vi } from 'vitest'
import { SyntaxClient, type SyntaxTransport } from './syntax-client'
import type { Projection, SyntaxWorkerMessage, SyntaxWorkerReply } from './types'

class Transport extends EventTarget implements SyntaxTransport {
  sent: SyntaxWorkerMessage[] = []
  terminated = false
  terminationCount = 0
  failPost = false
  postMessage(message: SyntaxWorkerMessage): void {
    if (this.failPost) throw new Error('transport failed')
    this.sent.push(structuredClone(message))
  }
  terminate(): void { this.terminated = true; this.terminationCount++ }
  reply(data: SyntaxWorkerReply): void { this.dispatchEvent(new MessageEvent('message', { data })) }
}

function projection(revision: number): Projection {
  return { revision, mode: 'visual', byteLength: 3,
    nodes: [{ kind: 'editable', range: { from: 0, to: 3 }, text: 'abc' }], diagnostics: [] }
}

describe('SyntaxClient', () => {
  afterEach(() => { vi.useRealTimers() })
  it('accepts rapid ordered requests without waiting and rejects old replies', async () => {
    const transport = new Transport()
    const client = new SyntaxClient(transport)
    const outcomes = Promise.allSettled([
      client.open(1, 'abc'), client.apply(1, 2, []), client.apply(2, 3, []),
    ])
    expect(transport.sent.map(message => message.request.revision)).toEqual([1, 2, 3])
    transport.reply({ id: 3, projection: projection(3) })
    transport.reply({ id: 1, projection: projection(1) })
    transport.reply({ id: 2, projection: projection(2) })
    const results = await outcomes
    expect(results[0]).toMatchObject({ status: 'rejected', reason: { code: 'stale_revision' } })
    expect(results[1]).toMatchObject({ status: 'rejected', reason: { code: 'stale_revision' } })
    expect(results[2]).toEqual({ status: 'fulfilled', value: projection(3) })
    client.destroy()
  })

  it('rejects lone surrogates and unsafe revisions before posting', async () => {
    const transport = new Transport()
    const client = new SyntaxClient(transport)
    await expect(client.open(1, '\ud800')).rejects.toMatchObject({ code: 'invalid_boundary' })
    await expect(client.open(1.5, 'abc')).rejects.toMatchObject({ code: 'invalid_revision' })
    await expect(client.open(Number.MAX_SAFE_INTEGER + 1, 'abc')).rejects.toMatchObject({ code: 'invalid_revision' })
    expect(transport.sent).toEqual([])
    client.destroy()
  })

  it('reports worker failure and releases pending requests on destroy', async () => {
    const transport = new Transport()
    const client = new SyntaxClient(transport)
    const result = client.open(1, 'abc').catch(error => error.code)
    expect(transport.sent).toHaveLength(1)
    transport.dispatchEvent(new Event('error'))
    expect(await result).toBe('unavailable')
    client.destroy()
    expect(transport.terminated).toBe(true)
    await expect(client.apply(1, 2, [])).rejects.toMatchObject({ code: 'unavailable' })
  })

  it('rejects replies whose revision differs from the requested revision', async () => {
    const transport = new Transport()
    const client = new SyntaxClient(transport)
    const result = client.open(1, 'abc').catch(error => error.code)
    expect(transport.sent).toHaveLength(1)
    transport.reply({ id: 1, projection: projection(9) })
    expect(await result).toBe('invalid_request')
    expect(transport.terminationCount).toBe(1)
    await expect(client.apply(1, 2, [])).rejects.toMatchObject({ code: 'unavailable' })
    client.destroy()
  })

  it.each(['fatal', 'unavailable'] as const)('retires on an unknown-id %s reply before any late success', async kind => {
    const transport = new Transport()
    const client = new SyntaxClient(transport)
    const result = client.open(1, 'abc').catch(error => error.code)
    transport.reply({ id: 999, ...(kind === 'fatal' ? { fatal: true, error: { code: 'invalid_request' } }
      : { error: { code: 'unavailable' } }) } as SyntaxWorkerReply)
    transport.reply({ id: 1, projection: projection(1) })
    expect(await result).toBe('unavailable')
    await expect(client.open(2, 'abc')).rejects.toMatchObject({ code: 'unavailable' })
    client.destroy()
    expect(transport.terminationCount).toBe(1)
  })

  it('retires on a fatal reply for a completed request', async () => {
    const transport = new Transport()
    const client = new SyntaxClient(transport)
    const opened = client.open(1, 'abc')
    transport.reply({ id: 1, projection: projection(1) })
    await opened
    const result = client.apply(1, 2, []).catch(error => error.code)
    transport.reply({ id: 1, fatal: true } as SyntaxWorkerReply)
    transport.reply({ id: 2, projection: projection(2) })
    expect(await result).toBe('unavailable')
    expect(transport.terminationCount).toBe(1)
    client.destroy()
  })

  it('retires every pending request when one times out', async () => {
    vi.useFakeTimers()
    const transport = new Transport()
    const client = new SyntaxClient(transport)
    const first = client.open(1, 'abc').catch(error => error.code)
    vi.advanceTimersByTime(5000)
    const second = client.apply(1, 2, []).catch(error => error.code)
    vi.advanceTimersByTime(5000)
    transport.reply({ id: 2, projection: projection(2) })
    expect(await Promise.all([first, second])).toEqual(['unavailable', 'unavailable'])
    expect(vi.getTimerCount()).toBe(0)
    await expect(client.open(3, 'abc')).rejects.toMatchObject({ code: 'unavailable' })
    client.destroy()
    expect(transport.terminationCount).toBe(1)
  })

  it.each(['error', 'messageerror'])('terminates immediately on %s and destroy stays idempotent', async kind => {
    const transport = new Transport()
    const client = new SyntaxClient(transport)
    const result = client.open(1, 'abc').catch(error => error.code)
    transport.dispatchEvent(new Event(kind))
    expect(await result).toBe('unavailable')
    expect(transport.terminationCount).toBe(1)
    client.destroy()
    client.destroy()
    transport.dispatchEvent(new Event(kind))
    expect(transport.terminationCount).toBe(1)
  })

  it('retires all pending requests when posting fails', async () => {
    const transport = new Transport()
    const client = new SyntaxClient(transport)
    const first = client.open(1, 'abc').catch(error => error.code)
    transport.failPost = true
    const second = client.apply(1, 2, []).catch(error => error.code)
    transport.reply({ id: 1, projection: projection(1) })
    expect(await Promise.all([first, second])).toEqual(['unavailable', 'unavailable'])
    expect(transport.terminationCount).toBe(1)
    client.destroy()
  })

  it('requires an authoritative open after a native rejection invalidates pending edits', async () => {
    const transport = new Transport()
    const client = new SyntaxClient(transport)
    const results = Promise.allSettled([client.open(10, 'abc'), client.apply(10, 11, []), client.apply(11, 12, [])])
    transport.reply({ id: 2, error: { code: 'source_mismatch' } })
    transport.reply({ id: 1, projection: projection(10) })
    transport.reply({ id: 3, projection: projection(12) })
    expect(await results).toEqual([
      { status: 'rejected', reason: expect.objectContaining({ code: 'source_mismatch' }) },
      { status: 'rejected', reason: expect.objectContaining({ code: 'source_mismatch' }) },
      { status: 'rejected', reason: expect.objectContaining({ code: 'source_mismatch' }) },
    ])
    await expect(client.apply(12, 13, [])).rejects.toMatchObject({ code: 'stale_revision' })
    const opened = client.open(13, 'caller snapshot')
    transport.reply({ id: 4, projection: projection(13) })
    expect(await opened).toEqual(projection(13))
    const edited = client.apply(13, 14, [])
    transport.reply({ id: 5, projection: projection(14) })
    expect(await edited).toEqual(projection(14))
    expect(transport.terminationCount).toBe(0)
    client.destroy()
  })

  it('does not let an old native rejection invalidate a newer open generation', async () => {
    const transport = new Transport()
    const client = new SyntaxClient(transport)
    const old = client.open(10, 'abc').catch(error => error.code)
    const opened = client.open(20, 'caller snapshot')
    transport.reply({ id: 2, projection: projection(20) })
    expect(await opened).toEqual(projection(20))
    transport.reply({ id: 1, error: { code: 'source_mismatch' } })
    expect(await old).toBe('source_mismatch')
    const edited = client.apply(20, 21, [])
    transport.reply({ id: 3, projection: projection(21) })
    expect(await edited).toEqual(projection(21))
    client.destroy()
  })

  it.each([
    { kind: 'editable', range: { from: 0, to: 3 }, text: 'abc', role: 'unsupported' },
    { kind: 'editable', range: { from: 0, to: 3 }, text: 'abc', role: 'heading', level: 9 },
    { kind: 'editable', range: { from: 0, to: 3 }, text: 'abc', children: [{ kind: 'text', range: { from: 0, to: 4 }, text: 'abc', maps: [], marks: [] }] },
    { kind: 'editable', range: { from: 0, to: 3 }, text: 'abc', children: [{ kind: 'text', range: { from: 0, to: 3 }, text: 'abc', maps: [{ kind: 'identity', range: { from: 0, to: 3 }, display: { from: 0, to: 99 } }], marks: [] }] },
    { kind: 'editable', range: { from: 0, to: 3 }, text: 'abc', children: [{ kind: 'text', range: { from: 0, to: 3 }, text: 'abc', maps: [{ kind: 'identity', range: { from: 0, to: 3 }, display: { from: 0, to: 3 } }], marks: [{ kind: 'strong', range: { from: 0, to: 3 }, contentRange: { from: 0, to: 4 } }] }] },
    { kind: 'editable', range: { from: 0, to: 3 }, text: 'abc', capabilities: ['execute'] },
  ])('retires malformed nested source maps without exposing them to the editor', async node => {
    const transport = new Transport(), client = new SyntaxClient(transport)
    const result = client.open(1, 'abc').catch(error => error.code)
    transport.reply({ id: 1, projection: { ...projection(1), nodes: [node] } as unknown as Projection })
    expect(await result).toBe('invalid_request')
    expect(transport.terminationCount).toBe(1)
  })

})
