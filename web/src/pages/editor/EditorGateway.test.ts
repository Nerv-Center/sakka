import { expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { defineComponent, h, ref, shallowRef } from 'vue'
import { createMemoryHistory, createRouter, RouterView } from 'vue-router'
import { createSourceSession } from '../../editor/visual/source-session'
import { documentFixture, postFixture } from '../../composables/visual-post/test-fixtures'
import EditorGateway from './EditorGateway.vue'
vi.mock('../../api/client', () => ({ getSpace: async () => ({ slug: 'blog', name: 'Blog', space_type: 'blog' }), listSpaces: async () => [], listCategories: async () => [{ slug: 'journal', name: 'Journal' }], getMySpacePermission: async () => ({ can_write: true }), getSettings: async () => ({ config: {} }) }))
vi.mock('../../composables/useAuth', () => ({ useAuth: () => ({ user: ref({ id: 7, username: 'Lea' }), onBeforeLogout: () => () => {} }) }))
vi.mock('../../api/post-documents', () => ({ resolvePostDocument: vi.fn(async () => postFixture()), adoptPostDocument: vi.fn() }))
it('internal route adoption and same-document moves retain the live source owner and history', async () => {
  const leave = vi.fn(async () => true), owners: ReturnType<typeof createSourceSession>[] = []
  const Stub = defineComponent({ name: 'ManagedPostEditor', emits: ['saved'], setup(_, { expose }) {
    const session = createSourceSession(documentFixture()), saved = shallowRef(postFixture()); owners.push(session)
    expose({ canLeave: leave, owner: { saved, session } }); return () => h('div', 'Editor')
  } })
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/write/:space?/:category?/:slug?', component: EditorGateway }] })
  await router.push('/write/blog/journal'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
  const first = owners[0]!
  first.transact({ baseRevision: 0, origin: 'metadata', edits: [], envelope: { metadata: { title: 'Later B' } }, selection: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: 'B' })
  wrapper.findComponent(Stub).vm.$emit('saved', postFixture()); await flushPromises()
  expect(router.currentRoute.value.path).toBe('/write/blog/journal/a-story')
  expect(owners).toHaveLength(1); expect(leave).not.toHaveBeenCalled()
  expect(first.snapshot().document.metadata.title).toBe('Later B')
  const moved = postFixture(); moved.location.slug = 'moved'
  wrapper.findComponent(Stub).vm.$emit('saved', moved); await flushPromises()
  expect(router.currentRoute.value.path).toBe('/write/blog/journal/moved'); expect(owners).toHaveLength(1)
  first.undo(); expect(first.snapshot().document.metadata.title).toBe('Title')
  wrapper.unmount()
})
it('query-only navigation to another draft settles and guards before replacing the source owner', async () => {
  const firstId = '11111111-1111-4111-8111-111111111111', secondId = '33333333-3333-4333-8333-333333333333'
  const leave = vi.fn(async () => false), mounted: string[] = []
  const Stub = defineComponent({ props: { draftSessionId: String }, setup(props, { expose }) {
    mounted.push(props.draftSessionId!); expose({ canLeave: leave }); return () => h('div', props.draftSessionId)
  } })
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/write/:space?/:category?/:slug?', component: EditorGateway }] })
  await router.push(`/write/blog/journal?draft=${firstId}`); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
  await router.push(`/write/blog/journal?draft=${secondId}`); await flushPromises()
  expect(leave).toHaveBeenCalledTimes(1)
  expect(router.currentRoute.value.query.draft).toBe(firstId); expect(mounted).toEqual([firstId])
  leave.mockResolvedValue(true)
  await router.push(`/write/blog/journal?draft=${secondId}`); await flushPromises()
  expect(mounted).toEqual([firstId, secondId]); expect(router.currentRoute.value.query.draft).toBe(secondId)
  wrapper.unmount()
})