import { expect, it } from 'vitest'
import { ref, shallowRef } from 'vue'
import { flushPromises } from '@vue/test-utils'
import { createExplicitSave } from './explicit-save'
import type { VisualPostDocument } from '../useVisualPostDocument'
import type { SaveResult } from '../../editor/visual/save-flight'
import { deferred } from './test-fixtures'

function fixture() {
  const busy = ref(false), free = ref(true), sent: (string | null)[] = [], replies: ReturnType<typeof deferred<SaveResult>>[] = []
  const conflict = ref(false), pendingSave = shallowRef<unknown>()
  async function run() {
    const reply = deferred<SaveResult>()
    replies.push(reply); busy.value = true
    const result = await reply.promise
    pendingSave.value = result.kind === 'saved' ? undefined : { mode: { kind: 'automatic' }, requested: { revision: 0 } }; busy.value = false
    // The document is free some time before the caller has the answer.
    await flushPromises()
    return result
  }
  const owner = { busy, conflict, pendingSave, session: { snapshot: () => ({ revision: 0 }) }, retry: run,
    save(_creation: unknown, _kind: unknown, schedule: string | null) { sent.push(schedule); return run() } } as unknown as VisualPostDocument
  const saves = createExplicitSave(owner, { free: () => free.value, signedOut: () => false, settled: async () => {}, creation: () => ({ category: 'journal' }), answered() {} })
  const answer = async () => { replies.shift()!.resolve({ kind: 'saved', ack: { localRevision: 0 } } as SaveResult); await flushPromises(); await flushPromises() }
  const lose = async () => { replies.shift()!.resolve({ kind: 'failed', saved: 'unknown', code: 'transport' }); await flushPromises(); await flushPromises() }
  return { owner, saves, sent, answer, lose, free, conflict, pendingSave }
}

it('sends the same text once when it is asked for during a save that another part of the page started', async () => {
  const { saves, sent, answer } = fixture()
  const running = saves.save('4'), asked = saves.ask('4')
  await flushPromises()
  await answer()
  expect(sent).toEqual(['4'])
  await Promise.all([running, asked])
  expect(saves.unsent.value).toBe(false)
  saves.dispose()
})

it('sends a save again once the author keeps its text, which was stored and replaced since', async () => {
  const { saves, sent, answer, conflict, pendingSave } = fixture()
  conflict.value = true; pendingSave.value = { mode: { kind: 'explicit', expectedScheduleVersion: '4' }, requested: { revision: 0 } }
  const again = saves.resend()
  await answer(); await again
  expect(saves.unsent.value).toBe(true)
  expect(sent).toEqual([])
  conflict.value = false
  await flushPromises()
  expect(sent).toEqual(['4'])
  await answer()
  expect(saves.unsent.value).toBe(false)
  saves.dispose()
})

it('keeps a save that was asked for during an automatic save whose answer gets lost', async () => {
  const { owner, saves, sent, answer, lose } = fixture()
  void owner.save({ category: 'journal' }, 'automatic', null)
  const asked = saves.ask('4')
  await flushPromises(); await lose(); await asked
  expect(saves.unsent.value).toBe(true)
  void saves.resend(); await flushPromises()
  await answer()
  expect(sent).toEqual([null, '4'])
  await answer()
  expect(saves.unsent.value).toBe(false)
  saves.dispose()
})

it('ends the wait of a save that cannot go out any more', async () => {
  const { saves, sent, free } = fixture()
  free.value = false
  const asked = saves.ask('4')
  await flushPromises()
  expect(saves.unsent.value).toBe(true)
  saves.dispose()
  await asked
  free.value = true
  await flushPromises()
  expect(sent).toEqual([])
})
