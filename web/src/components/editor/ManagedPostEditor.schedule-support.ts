/** Shared setup for the ManagedPostEditor tests about schedules and saves the author asked for: a server that keeps one schedule. */
import { expect, vi } from 'vitest'
import { flushPromises, type VueWrapper } from '@vue/test-utils'
import { markRaw } from 'vue'
import type { PostSchedule, SaveFlight } from '../../editor/visual/save-flight'
import { SignedOutError } from '../../api/http-error'
import { deferred, postFixture } from '../../composables/visual-post/test-fixtures'
import { api, hoisted, mountEditor, server, signInAs, waitForAutomaticSave } from './ManagedPostEditor.test-support'

const MISSED = 'This post is scheduled without the latest changes. Save again to include them.'
/** Whether the page says that the schedule publishes the post without its last changes. */
export const missed = (wrapper: VueWrapper) => wrapper.findAll('.editor-notice').some(line => line.text() === MISSED)

/**
 * The server after another tab scheduled the draft it holds, revision 1 of the post this tab has open unless given. An explicit save moves
 * the schedule only when it names it, and text the server already holds gets no new revision.
 */
export function scheduledElsewhere(held = postFixture()) {
  const flights: SaveFlight[] = []
  let saved = held
  const schedule: PostSchedule = { version: '1', savedRevision: held.draftRevision, state: 'waiting', dueAt: '2030-01-01T00:00:00Z', operationId: null }
  hoisted.transport = async flight => {
    flights.push(flight)
    const changed = JSON.stringify(flight.requested.document) !== JSON.stringify(saved.document)
    const draftRevision = changed ? String(Number(saved.draftRevision) + 1) : saved.draftRevision
    if (flight.mode?.kind === 'explicit' && flight.mode.expectedScheduleVersion === schedule.version) schedule.savedRevision = draftRevision
    saved = { ...postFixture(flight.requested.document, draftRevision), schedule: { ...schedule } }
    return saved
  }
  return { flights, schedule, latest: () => saved }
}
export const known = (flights: SaveFlight[]) => flights.map(flight => flight.mode?.expectedScheduleVersion)

/** Presses Ctrl+S, which reaches the page from the element the author types in. */
export async function press(wrapper: VueWrapper, options: KeyboardEventInit = {}) {
  await wrapper.get('main').trigger('keydown', { key: 's', ctrlKey: true, ...options }); await flushPromises()
}
/** Holds back the answer to the next save until `answer`, which loses it when given `lost`. */
export function heldAnswer() {
  const save = hoisted.transport, held = deferred<void>()
  hoisted.transport = async flight => { hoisted.transport = save; const state = await save(flight); await held.promise; return state }
  return async (lost?: 'lost') => {
    if (lost) held.reject(new TypeError('Failed to fetch')); else held.resolve()
    await flushPromises()
  }
}
/** An unfinished change whose automatic save waits for its answer, on a post that another tab scheduled or whose schedule is on screen. */
export async function savingAutomatically(onScreen = false) {
  const elsewhere = scheduledElsewhere(), answer = heldAnswer()
  const mounted = await mountEditor(markRaw({ ...postFixture(), schedule: onScreen ? { ...elsewhere.schedule } : null }))
  vi.useFakeTimers()
  mounted.owner.editMetadata({ summary: 'Unfinished' })
  await waitForAutomaticSave()
  expect(elsewhere.flights).toHaveLength(1)
  return { ...elsewhere, ...mounted, answer }
}
export const kinds = (flights: SaveFlight[]) => flights.map(flight => flight.mode?.kind)

/** The next save finds the session ended. */
export function endSession() {
  const save = hoisted.transport
  hoisted.transport = async () => { hoisted.transport = save; throw new SignedOutError() }
}
/** The page's author signs in again in another tab and comes back to this one. */
export async function signInAgain() {
  signInAs('7')
  window.dispatchEvent(new Event('focus')); await flushPromises()
}

/**
 * Opens the schedule dialog and confirms it. The server then schedules the draft revision that the request names, or refuses. `sent` lists
 * the requests for a schedule and every save in the order they went out.
 */
export async function scheduling(refuses = false) {
  const elsewhere = scheduledElsewhere(), sent: string[] = [], save = hoisted.transport
  elsewhere.schedule.state = 'cancelled'
  hoisted.transport = async flight => { sent.push(flight.mode!.kind); return save(flight) }
  vi.stubGlobal('fetch', vi.fn(async (_url: string, init?: RequestInit) => {
    sent.push('schedule')
    if (refuses) return new Response(JSON.stringify({ code: 'conflict', error: 'Try again later.' }), { status: 409 })
    Object.assign(elsewhere.schedule, { version: '2', state: 'waiting', savedRevision: JSON.parse(String(init?.body)).expectedRevision })
    server.post = { ...elsewhere.latest(), schedule: { ...elsewhere.schedule } }
    return new Response(JSON.stringify(elsewhere.schedule))
  }))
  const mounted = await mountEditor(markRaw(postFixture()))
  async function confirm() {
    await mounted.wrapper.find('button[aria-label="Article settings"]').trigger('click')
    mounted.wrapper.findComponent({ name: 'ManagedArticleSettings' }).vm.$emit('schedule'); await flushPromises()
    await mounted.wrapper.get('input[type="datetime-local"]').setValue('2099-01-01T10:00')
    await mounted.wrapper.findAll('.modal-actions button').find(item => item.text() === 'Schedule')!.trigger('click'); await flushPromises()
  }
  return { ...elsewhere, ...mounted, sent, confirm }
}
/** Holds back the next read of the post until the returned function is called. */
export function heldRead() {
  const held = deferred<void>()
  api.getPostDocument.mockImplementationOnce(async () => { await held.promise; return server.post! })
  return async () => { held.resolve(); await flushPromises(); await flushPromises() }
}
