import { beforeEach, describe, expect, it } from 'vitest'
import { enqueueFileSave, pendingSaves, resetFileSaveQueues, whenIdle } from './media-save-queue'

beforeEach(() => resetFileSaveQueues())

describe('media-save-queue', () => {
  it('runs the jobs of one file one after the other', async () => {
    const order: string[] = []
    let release: () => void = () => {}
    const first = enqueueFileSave('a.jpg', () => new Promise<void>(resolve => { release = () => { order.push('first'); resolve() } }))
    const second = enqueueFileSave('a.jpg', async () => { order.push('second') })
    expect(pendingSaves('a.jpg')).toBe(2)
    await Promise.resolve()
    expect(order).toEqual([])
    release()
    await Promise.all([first, second])
    expect(order).toEqual(['first', 'second'])
    expect(pendingSaves('a.jpg')).toBe(0)
  })

  it('a_rejected_job_does_not_block_the_next', async () => {
    const failing = enqueueFileSave('a.jpg', async () => { throw new Error('boom') })
    const next = enqueueFileSave('a.jpg', async () => undefined)
    await expect(failing).rejects.toThrow('boom')
    await expect(next).resolves.toBeUndefined()
    expect(pendingSaves('a.jpg')).toBe(0)
  })

  it('a_job_that_throws_before_its_first_await_does_not_block_the_next', async () => {
    const failing = enqueueFileSave('a.jpg', () => { throw new Error('sync boom') })
    const next = enqueueFileSave('a.jpg', async () => undefined)
    await expect(failing).rejects.toThrow('sync boom')
    await expect(next).resolves.toBeUndefined()
  })

  it('whenIdle_settles_after_the_last_queued_job_even_if_it_failed', async () => {
    void enqueueFileSave('a.jpg', async () => { throw new Error('boom') }).catch(() => undefined)
    await expect(whenIdle('a.jpg')).resolves.toBeUndefined()
    expect(pendingSaves('a.jpg')).toBe(0)
  })

  it('does_not_hold_up_another_file', async () => {
    void enqueueFileSave('a.jpg', () => new Promise<void>(() => {}))
    await expect(enqueueFileSave('b.jpg', async () => undefined)).resolves.toBeUndefined()
  })
})
