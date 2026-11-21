import { defineComponent, h, shallowRef } from 'vue'
import { postFixture } from '../../../src/composables/visual-post/test-fixtures'
import type { PostDocumentState } from '../../../src/editor/visual/save-flight'

/** Answers for the next leave checks; once empty, the editor lets the page go. */
const answers: boolean[] = []
let mounts = 0
export const fixture = { answer: (...values: boolean[]) => { answers.push(...values) }, mounts: () => mounts }
/**
 * Stands in for the post editor: its first leave or sign-out check confirms the first save of
 * the post, as a waiting automatic save does, and every check then answers from `answers`.
 */
export default defineComponent({ name: 'ManagedPostEditor', props: { draftSessionId: String }, emits: ['saved'], setup(props, { expose, emit }) {
  mounts++
  const saved = shallowRef<PostDocumentState>()
  async function check() {
    if (!saved.value) { saved.value = postFixture(); emit('saved', saved.value) }
    await new Promise(resolve => setTimeout(resolve))
    return answers.shift() ?? true
  }
  expose({ owner: { saved }, canLeave: check, canSignOut: check, stopForSignOut() {} })
  return () => h('p', { class: 'editor' }, `Editor ${props.draftSessionId ?? ''}`)
} })
