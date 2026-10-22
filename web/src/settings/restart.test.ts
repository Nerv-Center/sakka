import { beforeEach, describe, expect, it } from 'vitest'
import { loadRestartPending, recordRestartPending, restartPending } from './restart'

beforeEach(() => recordRestartPending([]))

describe('settings waiting for a restart', () => {
  it('takes the whole list from each response', () => {
    recordRestartPending(['base_url'])
    expect(restartPending.value).toEqual(['base_url'])

    recordRestartPending([])
    expect(restartPending.value).toEqual([])
  })

  it('loads the list from the settings read', async () => {
    await loadRestartPending(async () => ({ values: {}, restart_required: ['base_url'] }))
    expect(restartPending.value).toEqual(['base_url'])
  })

  it('keeps the list of a save that answered while the read was in flight', async () => {
    let answer!: (resp: { values: unknown; restart_required: string[] }) => void
    const load = loadRestartPending(() => new Promise(resolve => { answer = resolve }))

    recordRestartPending([])
    answer({ values: {}, restart_required: ['base_url'] })
    await load

    expect(restartPending.value).toEqual([])
  })
})
