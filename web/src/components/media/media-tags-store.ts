// The tags and Rating of the media file the Tags tab shows, and the changes still on their way to the server. A change
// stays in `changes` until its save succeeds or the user dismisses it, so a failed save keeps its chip and Retry across
// other saves, a tab switch and a file switch. It is module state because the Tags tab is unmounted when another tab or
// file is shown. `states` holds the file being shown and the files with a change; nothing else. Everything is dropped
// when the account signs out.
import { reactive } from 'vue'
import { HttpError } from '@/api/http-error'
import { getMediaTags, updateMediaTags, type MediaTag, type MediaTags, type MediaTagsPatch } from '@/api/media-tags'
import { enqueueFileSave, pendingSaves, saveClock, savesFinishedSince, whenIdle } from '@/components/media/media-save-queue'

/** One tag added or removed, or the chosen Rating; `reason` is set once its save has failed. */
export interface TagChange {
  seq: number
  /** `add:<tag>`, `remove:<tag>` or `rating`: a new change with the key of an older one replaces it. */
  key: string
  patch?: MediaTagsPatch
  /** The tag of an add, shown as a chip until the server lists it. */
  tag?: MediaTag
  /** The name of the tag an add or remove is about, for messages. */
  label?: string
  /** The chosen Rating tag, null for Not rated. */
  rating?: number | null
  reason?: string
}

type Describe = (e: unknown) => string

const states = reactive<Record<string, MediaTags>>({})
const changes = reactive<Record<string, TagChange[]>>({})
let viewed: string | null = null
let seq = 0
/** Counts sign-outs, so an answer that arrives after one is not kept for the next account. */
let generation = 0

function prune() {
  for (const filename of Object.keys(states)) {
    if (filename !== viewed && !changes[filename]?.length) delete states[filename]
  }
}

/** Forgets everything; also on sign-out. */
export function resetMediaTagsStore() {
  generation++
  viewed = null
  for (const filename of Object.keys(states)) delete states[filename]
  for (const filename of Object.keys(changes)) delete changes[filename]
}

if (typeof window !== 'undefined') window.addEventListener('sakka:logout', resetMediaTagsStore)

/**
 * Loads a file's tags and keeps them as the shown file's. The request does not wait in the save queue; an answer that
 * arrives while a save of the file is pending, or after one finished meanwhile, may predate it, so it is dropped and
 * the request runs again once the file's saves are done.
 */
export async function loadMediaTags(filename: string): Promise<void> {
  viewed = filename
  prune()
  const mine = generation
  for (;;) {
    const clock = saveClock()
    const state = await getMediaTags(filename)
    if (mine !== generation) return
    if (pendingSaves(filename) === 0 && !savesFinishedSince(filename, clock)) {
      if (viewed === filename) states[filename] = state
      return
    }
    await whenIdle(filename)
  }
}

/** The Tags tab no longer shows the file. */
export function releaseMediaTags(filename: string) {
  if (viewed === filename) viewed = null
  prune()
}

export function mediaTagsState(filename: string): MediaTags | undefined {
  return states[filename]
}

/** The server's tags and the chips of adds that have not been saved. */
export function shownTags(filename: string): MediaTag[] {
  const saved = states[filename]?.tags ?? []
  const unsaved = (changes[filename] ?? [])
    .map(c => c.tag)
    .filter((tag): tag is MediaTag => tag !== undefined && !saved.some(s => s.id === tag.id))
  return [...saved, ...unsaved]
}

export function shownRating(filename: string): number | null {
  const chosen = (changes[filename] ?? []).find(c => c.key === 'rating')
  return chosen ? chosen.rating ?? null : states[filename]?.rating ?? null
}

export function failedChanges(filename: string): TagChange[] {
  return (changes[filename] ?? []).filter(c => c.reason !== undefined)
}

/** Files with a failed change, for the banners above the panel. */
export function failedFiles(): string[] {
  return Object.keys(changes).filter(filename => failedChanges(filename).length > 0)
}

function drop(filename: string, key: string, atSeq?: number) {
  const list = changes[filename]
  if (list) {
    const index = list.findIndex(c => c.key === key && (atSeq === undefined || c.seq === atSeq))
    if (index >= 0) list.splice(index, 1)
    if (list.length === 0) delete changes[filename]
  }
  prune()
}

/** What the server must be told for a Rating choice, from the rating it holds now; null when it already matches. */
function ratingPatch(filename: string, chosen: number | null): MediaTagsPatch | null {
  const held = states[filename]?.rating ?? null
  if (chosen === held) return null
  return chosen === null ? { add: [], remove: [held!] } : { add: [chosen], remove: [] }
}

function run(filename: string, change: Omit<TagChange, 'seq' | 'reason'>, describe: Describe, retry = false): Promise<void> {
  const entry: TagChange = { ...change, seq: ++seq }
  const mine = generation
  drop(filename, entry.key)
  ;(changes[filename] ??= []).push(entry)
  const live = () => changes[filename]?.find(c => c.key === entry.key && c.seq === entry.seq)
  return enqueueFileSave(filename, async () => {
    // Dismissed or replaced while it waited its turn.
    if (!live()) return
    try {
      const patch = entry.key === 'rating' ? ratingPatch(filename, entry.rating ?? null) : entry.patch ?? null
      const state = patch ? await updateMediaTags(filename, patch) : undefined
      if (mine !== generation) return
      if (state) states[filename] = state
      drop(filename, entry.key, entry.seq)
    } catch (e: unknown) {
      if (mine !== generation) return
      // The tag or the file is gone: there is nothing left to retry.
      if (retry && e instanceof HttpError && e.status === 404) { drop(filename, entry.key, entry.seq); return }
      const failed = live()
      if (failed) failed.reason = describe(e)
    }
  })
}

export function addTag(filename: string, tag: MediaTag, describe: Describe): Promise<void> {
  if (shownTags(filename).some(t => t.id === tag.id)) return Promise.resolve()
  return run(filename, { key: `add:${tag.id}`, patch: { add: [tag.id], remove: [] }, tag, label: tag.name }, describe)
}

export function removeTag(filename: string, tag: MediaTag, describe: Describe): Promise<void> {
  // A chip whose add never saved has nothing to remove on the server.
  if ((changes[filename] ?? []).some(c => c.key === `add:${tag.id}` && c.reason !== undefined)) {
    drop(filename, `add:${tag.id}`)
    return Promise.resolve()
  }
  return run(filename, { key: `remove:${tag.id}`, patch: { add: [], remove: [tag.id] }, label: tag.name }, describe)
}

export function setRating(filename: string, rating: number | null, describe: Describe): Promise<void> {
  if (rating === shownRating(filename)) return Promise.resolve()
  return run(filename, { key: 'rating', rating }, describe)
}

export function retryChange(filename: string, key: string, describe: Describe): Promise<void> {
  const change = (changes[filename] ?? []).find(c => c.key === key)
  if (!change) return Promise.resolve()
  return run(filename, { key: change.key, patch: change.patch, tag: change.tag, label: change.label, rating: change.rating }, describe, true)
}

export function dismissChange(filename: string, key: string) {
  drop(filename, key)
}
