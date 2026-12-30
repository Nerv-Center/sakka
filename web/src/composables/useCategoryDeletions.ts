import { onScopeDispose, ref } from 'vue'
import {
  keepCategory, listCategoryDeletions, resumeCategoryDeletion, stopCategoryDeletion,
} from '@/api/client'
import type { CategoryDeletion } from '@/api/generated'

const POLL_MS = 2000

/**
 * The category deletes of one space, asked for again every two seconds while any of them runs.
 * `onFinished` is called once for a delete last seen running and now seen finished.
 */
export function useCategoryDeletions(space: string, onFinished: (d: CategoryDeletion) => void) {
  const deletions = ref<CategoryDeletion[]>([])
  let timer: ReturnType<typeof setTimeout> | undefined
  /** Raised by every action here, so that a list asked for before the action cannot undo it. */
  let version = 0
  let disposed = false

  function schedule() {
    clearTimeout(timer)
    timer = undefined
    if (disposed || !deletions.value.some(d => d.state === 'running')) return
    timer = setTimeout(() => { load().catch(schedule) }, POLL_MS)
  }

  async function load() {
    const asked = version
    const list = await listCategoryDeletions(space)
    if (disposed || asked !== version) return
    const running = new Set(deletions.value.filter(d => d.state === 'running').map(d => d.id))
    deletions.value = list
    schedule()
    for (const deletion of list) {
      if (deletion.state === 'finished' && running.has(deletion.id)) onFinished(deletion)
    }
  }

  function add(deletion: CategoryDeletion) {
    version++
    deletions.value = [...deletions.value.filter(d => d.id !== deletion.id), deletion]
    schedule()
  }

  /** The delete of a category that has not ended: running, or stopped. */
  function forCategory(slug: string) {
    return deletions.value.find(d => d.category === slug && (d.state === 'running' || d.state === 'stopped'))
  }

  async function act(call: (space: string, slug: string) => Promise<CategoryDeletion>, slug: string) {
    add(await call(space, slug))
  }

  onScopeDispose(() => {
    disposed = true
    clearTimeout(timer)
  })

  return {
    deletions,
    forCategory,
    load,
    add,
    stop: (slug: string) => act(stopCategoryDeletion, slug),
    resume: (slug: string) => act(resumeCategoryDeletion, slug),
    keep: (slug: string) => act(keepCategory, slug),
  }
}
