import { afterEach, expect, it, vi } from 'vitest'
import { openGate } from '../../composables/visual-post/session-gate'
import { config, mount, type VueWrapper } from '@vue/test-utils'
import { EditorView } from '@codemirror/view'
import { createSourceSession } from '../../editor/visual/source-session'
import { createRecoveryStore } from '../../editor/visual/recovery'
import { useVisualPostDocument } from '../../composables/useVisualPostDocument'
import { documentFixture, postFixture, memoryStorage, ids } from '../../composables/visual-post/test-fixtures'
import ManagedSourceEditor from './ManagedSourceEditor.vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
vi.mock('../../api/client', () => ({ listLibModules: async () => [] }))
const wrappers: VueWrapper[] = []
afterEach(() => { vi.useRealTimers(); wrappers.splice(0).forEach(wrapper => wrapper.unmount()) })
function mountSource(session: ReturnType<typeof createSourceSession>) {
  const wrapper = mount(ManagedSourceEditor, { props: { session, active: true, lsp: { enabled: false, projectRootUri: '', space: 'blog', documentPath: 'content/blog/journal/a-story.typ' } }, attachTo: document.body })
  wrappers.push(wrapper)
  const view = EditorView.findFromDOM(wrapper.element.querySelector('.cm-content')!)!
  return { wrapper, view }
}
function compose(view: EditorView, type: 'compositionstart' | 'compositionend') {
  view.contentDOM.dispatchEvent(new CompositionEvent(type, { bubbles: true }))
}
it('waits for canonical composition after native compositionend before Save and a visual edit', async () => {
  const transport = vi.fn(async flight => postFixture(flight.requested.document, '2'))
  const owner = await useVisualPostDocument({ gate: openGate, editSession: 'test-session', userId: '7', space: 'blog', target: { kind: 'post', postId: ids.post }, initial: postFixture(documentFixture('a')), recovery: createRecoveryStore(memoryStorage()), transport })
  const { wrapper, view } = mountSource(owner.session)
  compose(view, 'compositionstart')
  view.dispatch({ changes: { from: 0, insert: 'に' }, userEvent: 'input.type.compose' })
  // The adapter keeps the composition open for 50 ms after compositionend. Fake timers make that
  // window independent of how fast the machine runs the lines between the two checks.
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  compose(view, 'compositionend')
  view.dispatch({ changes: { from: 0, to: 1, insert: '日本' }, selection: { anchor: 2 }, userEvent: 'input.type.compose' })
  const save = wrapper.vm.settled().then(() => owner.save({ category: 'journal', slug: 'a-story' }))
  await vi.advanceTimersByTimeAsync(49)
  expect(transport).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(1)
  await save
  vi.useRealTimers()
  expect(transport.mock.calls[0]![0].requested.document.body).toBe('日本a')
  const current = owner.session.snapshot()
  const visual = owner.session.transact({ baseRevision: current.revision, origin: 'visual', historyGroup: 'visual',
    edits: [{ range: { from: 6, to: 6 }, expected: '', insert: 'B' }], selection: { anchor: 6, head: 6, affinity: 'after' } })
  expect(visual.kind).toBe('applied')
  expect(owner.session.snapshot().document.body).toBe('日本Ba')
  expect(owner.session.undo()?.document.body).toBe('日本a')
  expect(owner.session.undo()?.document.body).toBe('a')
  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1); await owner.dispose()
})
it('releases a pending bridge composition wait when its source view unmounts', async () => {
  const { wrapper, view } = mountSource(createSourceSession(documentFixture('a')))
  compose(view, 'compositionstart')
  let completed = false
  const waiting = wrapper.vm.settled().then(() => { completed = true })
  await Promise.resolve(); expect(completed).toBe(false)
  wrapper.unmount(); wrappers.splice(wrappers.indexOf(wrapper), 1)
  await Promise.race([waiting, new Promise(resolve => setTimeout(resolve, 20))])
  expect(completed).toBe(true)
})