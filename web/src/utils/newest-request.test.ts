import { expect, it, vi } from 'vitest'
import { createNewestRequest } from './newest-request'

function fixture() {
  const sent: { argument: string; resolve: (value: string) => void; reject: (error: Error) => void }[] = []
  const send = vi.fn((argument: string) => new Promise<string>((resolve, reject) => { sent.push({ argument, resolve, reject }) }))
  const succeeded = vi.fn(), failed = vi.fn(), ended = vi.fn()
  return { sent, send, succeeded, failed, ended, newest: createNewestRequest({ send, succeeded, failed, ended }) }
}

it('sends one request at a time and only the newest of those made meanwhile', async () => {
  const { sent, send, succeeded, ended, newest } = fixture()
  const first = newest.request('a')
  void newest.request('b')
  const last = newest.request('c')
  expect(send).toHaveBeenCalledTimes(1)
  sent[0]!.resolve('A'); await first
  expect(succeeded).not.toHaveBeenCalled(); expect(ended).not.toHaveBeenCalled()
  expect(sent.map(request => request.argument)).toEqual(['a', 'c'])
  sent[1]!.resolve('C'); await last
  expect(succeeded.mock.calls).toEqual([['C', 'c']]); expect(ended).toHaveBeenCalledTimes(1)
  expect(send).toHaveBeenCalledTimes(2)
})

it('sends the waiting request after a failure and drops the outdated error', async () => {
  const { sent, failed, newest } = fixture()
  const first = newest.request('a'), second = newest.request('b')
  sent[0]!.reject(new Error('Old')); await first
  expect(failed).not.toHaveBeenCalled()
  const error = new Error('New')
  sent[1]!.reject(error); await second
  expect(failed.mock.calls).toEqual([[error]])
})

it('resolves a replaced request only once the newer one has ended', async () => {
  const { sent, newest } = fixture()
  const first = newest.request('a')
  let ended = false
  const replaced = newest.request('b').then(() => { ended = true })
  void newest.request('c')
  sent[0]!.resolve('A'); await first; await Promise.resolve()
  expect(ended).toBe(false)
  sent[1]!.resolve('C'); await replaced
  expect(ended).toBe(true)
})

it('drops an answer that was outdated while it was on its way', async () => {
  const { sent, succeeded, ended, newest } = fixture()
  const first = newest.request('a')
  newest.outdate()
  sent[0]!.resolve('A'); await first
  expect(succeeded).not.toHaveBeenCalled(); expect(ended).not.toHaveBeenCalled()
  const second = newest.request('b')
  sent[1]!.resolve('B'); await second
  expect(succeeded.mock.calls).toEqual([['B', 'b']])
})

it('sends nothing after it is disposed and releases the waiting caller', async () => {
  const { sent, send, succeeded, newest } = fixture()
  const first = newest.request('a'), waiting = newest.request('b')
  newest.dispose()
  await waiting
  sent[0]!.resolve('A'); await first
  await newest.request('c')
  expect(send).toHaveBeenCalledTimes(1); expect(succeeded).not.toHaveBeenCalled()
})
