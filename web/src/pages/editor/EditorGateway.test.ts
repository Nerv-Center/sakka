import { beforeEach, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { defineComponent, getCurrentInstance, h, isReactive, nextTick, ref, shallowRef } from 'vue'
import { resolvePostDocument } from '../../api/post-documents'
import { getSettings, getSpace } from '../../api/client'
import { useLocale } from '../../composables/useLocale'
import { createMemoryHistory, createRouter, RouterView } from 'vue-router'
import { createSourceSession } from '../../editor/visual/source-session'
import { fileDraftSession } from '../../editor/visual/recovery'
import { documentFixture, postFixture } from '../../composables/visual-post/test-fixtures'
import { HttpError, SignedOutError } from '../../api/http-error'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import EditorGateway from './EditorGateway.vue'
import { signedOut as endSession } from '../../api/http-request'
/** What the server lists for the space. */
const listedCategories = vi.hoisted(() => ({ current: [] as { slug: string; name: string; deleting?: boolean }[] }))
// Sign-in is opened through the router; the mock records where the app was sent.
vi.mock('../../router', () => ({ router: { push: vi.fn(async () => {}) } }))
/** Ends the session as a 401 does, and returns where the app was sent. */
async function sessionEnds() {
  const { router } = await import('../../router')
  vi.mocked(router.push).mockClear()
  endSession()
  await vi.dynamicImportSettled(); await flushPromises()
  return vi.mocked(router.push).mock.calls
}
vi.mock('../../api/client', () => ({ getSpace: vi.fn(async () => ({ slug: 'blog', name: 'Blog', space_type: 'blog' })), listSpaces: async () => [], listCategories: async () => listedCategories.current, getMySpacePermission: async () => ({ can_write: true }), getSettings: vi.fn(async () => ({ config: {} })) }))
/** The sign-out checks the page registered. */
const logoutGuards = vi.hoisted(() => new Set<() => Promise<boolean>>())
/** What the page runs once every sign-out check has agreed. */
const logoutHooks = vi.hoisted(() => new Set<() => void | Promise<void>>())
/** The signed-in user every gateway sees; a test sets it to null to sign out. */
const user = vi.hoisted(() => ({ current: undefined as unknown as import('vue').Ref<{ id: number; username: string } | null> }))
/** Who the server says is signed in when the page asks after a sign-in elsewhere. */
const signedIn = vi.hoisted(() => ({ id: null as string | null }))
vi.mock('../../composables/useAuth', () => ({ useAuth: () => ({ user: user.current, currentUserId: async () => signedIn.id,
  onBeforeLogout: (guard: () => Promise<boolean>) => { logoutGuards.add(guard); return () => { logoutGuards.delete(guard) } },
  onLogout: (hook: () => void | Promise<void>) => { logoutHooks.add(hook); return () => { logoutHooks.delete(hook) } } }) }))
vi.mock('../../api/post-documents', () => ({ resolvePostDocument: vi.fn() }))
/** Whether loading the Typst editor's chunk fails, as it does when the connection drops. */
const typstChunk = vi.hoisted(() => ({ fails: false }))
vi.mock('./EditorDocument.vue', async () => {
  const { defineComponent, h } = await import('vue')
  const component = defineComponent({ name: 'EditorDocument', setup: () => () => h('div', 'Typst editor') })
  return { get default() { if (typstChunk.fails) throw new TypeError('Failed to fetch dynamically imported module'); return component } }
})
const blogSpace = { slug: 'blog', name: 'Blog', space_type: 'blog' }
beforeEach(() => {
  listedCategories.current = [{ slug: 'journal', name: 'Journal' }]
  user.current = ref({ id: 7, username: 'Lea' }); signedIn.id = null; localStorage.clear(); typstChunk.fails = false
  vi.mocked(getSpace).mockReset(); vi.mocked(getSpace).mockResolvedValue(blogSpace as never)
  vi.mocked(resolvePostDocument).mockReset(); vi.mocked(resolvePostDocument).mockResolvedValue({ kind: 'record', document: postFixture() })
})

it('opens a file post without creating a record or a draft query', async () => {
  const file = { kind: 'file' as const, location: postFixture().location, document: documentFixture(), sourceHash: 'abc', status: postFixture().status }
  vi.mocked(resolvePostDocument).mockResolvedValue(file)
  const fetch = vi.fn(); vi.stubGlobal('fetch', fetch)
  let mounts = 0
  const Stub = defineComponent({ props: ['file', 'initial', 'draftSessionId', 'draftSalt'], setup() { mounts++; return () => h('div', 'Editor') } })
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/write/:space?/:category?/:slug?', component: EditorGateway }] })
  await router.push('/write/blog/journal/a-story'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
  await vi.waitFor(() => expect(wrapper.findComponent(Stub).exists()).toBe(true))
  const editor = wrapper.findComponent(Stub)
  expect(editor.props('file')).toEqual({ location: file.location, document: file.document, sourceHash: 'abc', status: file.status })
  expect(isReactive(editor.props('file'))).toBe(false)
  expect(isReactive(editor.props('file').document)).toBe(false)
  expect(editor.props('initial')).toBeUndefined()
  expect(router.currentRoute.value.query.draft).toBeUndefined()
  const session = await fileDraftSession('7', file.location)
  expect([editor.props('draftSessionId'), editor.props('draftSalt')]).toEqual([session.id, localStorage.getItem('sakka:file-draft-salt:7')])
  expect(session.salt).toEqual(expect.any(String))
  expect(mounts).toBe(1)
  expect(fetch).not.toHaveBeenCalled()
  wrapper.unmount(); vi.unstubAllGlobals()
})

it('reopening a file post gives the editor the same draft session', async () => {
  vi.mocked(resolvePostDocument).mockResolvedValue({ kind: 'file', location: postFixture().location, document: documentFixture(), sourceHash: 'abc', status: postFixture().status })
  const Stub = defineComponent({ props: ['draftSessionId'], setup() { return () => h('div') } })
  const sessions: string[] = []
  for (let visit = 0; visit < 2; visit++) {
    const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/write/:space?/:category?/:slug?', component: EditorGateway }] })
    await router.push('/write/blog/journal/a-story'); await router.isReady()
    const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
    await vi.waitFor(() => expect(wrapper.findComponent(Stub).exists()).toBe(true))
    sessions.push(wrapper.findComponent(Stub).props('draftSessionId'))
    wrapper.unmount()
  }
  expect(sessions[0]).toMatch(/^[0-9a-f-]{36}$/)
  expect(sessions[1]).toBe(sessions[0])
})

it('opens a recorded post as before', async () => {
  const Stub = defineComponent({ props: ['file', 'initial'], setup() { return () => h('div') } })
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/write/:space?/:category?/:slug?', component: EditorGateway }] })
  await router.push('/write/blog/journal/a-story'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
  expect(wrapper.findComponent(Stub).props('initial')).toEqual(postFixture())
  expect(isReactive(wrapper.findComponent(Stub).props('initial').document)).toBe(false)
  expect(wrapper.findComponent(Stub).props('file')).toBeUndefined()
  wrapper.unmount()
})

it('returning to the post after opening another reloads it', async () => {
  const file = { kind: 'file' as const, location: postFixture().location, document: documentFixture(), sourceHash: 'abc', status: postFixture().status }
  const another = { ...postFixture(), location: { space: 'blog', category: 'journal', slug: 'another' } }
  vi.mocked(resolvePostDocument).mockResolvedValueOnce(file).mockResolvedValueOnce({ kind: 'record', document: another }).mockResolvedValueOnce(file)
  const Stub = defineComponent({ props: ['file'], setup(_, { expose }) { expose({ canLeave: async () => true }); return () => h('div') } })
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/write/:space?/:category?/:slug?', component: EditorGateway }] })
  await router.push('/write/blog/journal/a-story'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
  await vi.waitFor(() => expect(wrapper.findComponent(Stub).exists()).toBe(true))
  const firstPath = router.currentRoute.value.fullPath
  await router.push('/write/blog/journal/another'); await flushPromises()
  await router.push(firstPath); await flushPromises()
  expect(resolvePostDocument).toHaveBeenCalledTimes(3)
  expect(resolvePostDocument).toHaveBeenLastCalledWith('blog', 'journal', 'a-story')
  await vi.waitFor(() => expect(wrapper.findComponent(Stub).props('file')).toEqual({ location: file.location, document: file.document, sourceHash: 'abc', status: file.status }))
  wrapper.unmount()
})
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

const RestoringEditor = (leave: () => Promise<boolean>, mounted: (string | undefined)[]) => defineComponent({ name: 'ManagedPostEditor', props: { draftSessionId: String, file: Object }, emits: ['restored'],
  setup(props, { expose }) { mounted.push(props.draftSessionId); expose({ canLeave: leave }); return () => h('div') } })
it('discarding restored changes of a never-saved draft opens a new empty draft without asking to leave', async () => {
  const firstId = '11111111-1111-4111-8111-111111111111', leave = vi.fn(async () => false), mounted: (string | undefined)[] = []
  const Stub = RestoringEditor(leave, mounted)
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/write/:space?/:category?/:slug?', component: EditorGateway }] })
  await router.push(`/write/blog/journal?draft=${firstId}`); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
  expect(mounted).toEqual([firstId])
  wrapper.findComponent(Stub).vm.$emit('restored', undefined); await flushPromises()
  const next = router.currentRoute.value.query.draft
  expect(next).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/)
  expect(next).not.toBe(firstId)
  expect(router.currentRoute.value.path).toBe('/write/blog/journal')
  expect(mounted).toEqual([firstId, next])
  expect(getSpace).toHaveBeenCalledTimes(2)
  expect(leave).not.toHaveBeenCalled()
  wrapper.unmount()
})
it('tells only the editor opened after a restore that the post was scheduled without its text', async () => {
  const Stub = defineComponent({ name: 'ManagedPostEditor', props: { initial: Object, scheduleUnseen: Boolean }, emits: ['restored'], setup: (_, { expose }) => { expose({ canLeave: async () => true }); return () => h('div') } })
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/write/:space?/:category?/:slug?', component: EditorGateway }] })
  await router.push('/write/blog/journal/a-story'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
  const told = () => wrapper.findComponent(Stub).props('scheduleUnseen')
  const restored = postFixture(documentFixture('Restored version'), '2')
  expect(told()).toBe(false)
  wrapper.findComponent(Stub).vm.$emit('restored', restored, true); await flushPromises()
  expect(wrapper.findComponent(Stub).props('initial')).toEqual(restored)
  expect(told()).toBe(true)
  wrapper.findComponent(Stub).vm.$emit('restored', restored); await flushPromises()
  expect(told()).toBe(false)
  wrapper.findComponent(Stub).vm.$emit('restored', restored, true); await flushPromises()
  await router.push('/write/blog/journal/another-story'); await flushPromises()
  expect(told()).toBe(false)
  wrapper.unmount()
})
it('discarding restored changes of a file post opens the file again', async () => {
  const file = { kind: 'file' as const, location: postFixture().location, document: documentFixture(), sourceHash: 'abc', status: postFixture().status }
  vi.mocked(resolvePostDocument).mockResolvedValue(file)
  const leave = vi.fn(async () => false), mounted: (string | undefined)[] = []
  const Stub = RestoringEditor(leave, mounted)
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/write/:space?/:category?/:slug?', component: EditorGateway }] })
  await router.push('/write/blog/journal/a-story'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
  await vi.waitFor(() => expect(mounted).toHaveLength(1))
  wrapper.findComponent(Stub).vm.$emit('restored', undefined); await flushPromises()
  await vi.waitFor(() => expect(mounted).toHaveLength(2))
  expect(resolvePostDocument).toHaveBeenCalledTimes(2)
  expect(mounted[1]).toBe((await fileDraftSession('7', file.location)).id)
  expect(router.currentRoute.value.fullPath).toBe('/write/blog/journal/a-story')
  expect(wrapper.findComponent(Stub).props('file')).toEqual({ location: file.location, document: file.document, sourceHash: 'abc', status: file.status })
  expect(leave).not.toHaveBeenCalled()
  wrapper.unmount()
})

/** An editor whose leave check confirms a save of a new post, as a waiting automatic save does, and then answers. */
const SavingOnLeave = (answer: () => boolean, mounted: string[]) => defineComponent({ name: 'ManagedPostEditor', props: { draftSessionId: String }, emits: ['saved'], setup(props, { expose, emit }) {
  mounted.push(props.draftSessionId!)
  const saved = shallowRef<ReturnType<typeof postFixture>>()
  expose({ owner: { saved }, canLeave: async () => { saved.value = postFixture(); emit('saved', postFixture()); await flushPromises(); return answer() } })
  return () => h('div', 'Editor')
} })
function leaveRouter() {
  return createRouter({ history: createMemoryHistory(), routes: [{ path: '/write/:space?/:category?/:slug?', component: EditorGateway }, { path: '/home', component: { render: () => h('p', 'Home') } }] })
}

it('a save confirmed while leaving lets the navigation finish', async () => {
  const mounted: string[] = [], Stub = SavingOnLeave(() => true, mounted)
  const router = leaveRouter()
  await router.push('/write/blog/journal'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
  await vi.waitFor(() => expect(mounted).toHaveLength(1))
  const failure = await router.push('/home'); await flushPromises()
  expect(failure).toBeUndefined()
  expect(router.currentRoute.value.fullPath).toBe('/home')
  wrapper.unmount()
})

it('a save confirmed while going back leaves the previous history entry unchanged', async () => {
  const mounted: string[] = [], Stub = SavingOnLeave(() => true, mounted)
  const router = leaveRouter()
  await router.push('/home'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
  await router.push('/write/blog/journal'); await flushPromises()
  await vi.waitFor(() => expect(mounted).toHaveLength(1))
  const draft = router.currentRoute.value.fullPath
  router.back(); await flushPromises()
  await vi.waitFor(() => expect(router.currentRoute.value.fullPath).toBe('/home'))
  await flushPromises()
  expect(router.options.history.location).toBe('/home')
  router.forward(); await flushPromises()
  await vi.waitFor(() => expect(router.currentRoute.value.fullPath).toBe(draft))
  wrapper.unmount()
})

it('when the author stays, the address follows a save confirmed while leaving', async () => {
  const mounted: string[] = [], Stub = SavingOnLeave(() => false, mounted)
  const router = leaveRouter()
  await router.push('/write/blog/journal'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
  await vi.waitFor(() => expect(mounted).toHaveLength(1))
  await router.push('/home'); await flushPromises()
  expect(router.currentRoute.value.path).toBe('/write/blog/journal/a-story')
  expect(mounted).toHaveLength(1)
  wrapper.unmount()
})

it('signing out asks the editor its sign-out question, and staying keeps a save confirmed meanwhile', async () => {
  const mounted: string[] = [], leave = vi.fn(async () => true)
  const Stub = defineComponent({ name: 'ManagedPostEditor', props: { draftSessionId: String }, emits: ['saved'], setup(props, { expose, emit }) {
    mounted.push(props.draftSessionId!)
    const saved = shallowRef<ReturnType<typeof postFixture>>()
    expose({ owner: { saved }, canLeave: leave, canSignOut: async () => { saved.value = postFixture(); emit('saved', postFixture()); await flushPromises(); return false } })
    return () => h('div', 'Editor')
  } })
  const router = leaveRouter()
  await router.push('/write/blog/journal'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
  await vi.waitFor(() => expect(mounted).toHaveLength(1))
  expect(logoutGuards.size).toBe(1)
  const answers = await Promise.all([...logoutGuards].map(guard => guard()))
  await flushPromises()
  expect(answers).toEqual([false])
  expect(leave).not.toHaveBeenCalled()
  expect(router.currentRoute.value.path).toBe('/write/blog/journal/a-story')
  expect(mounted).toHaveLength(1)
  wrapper.unmount()
  expect(logoutGuards.size).toBe(0)
})

it('a logout that goes ahead stops the editor, and only then', async () => {
  const stop = vi.fn(), signOut = vi.fn(async () => true)
  const Stub = defineComponent({ name: 'ManagedPostEditor', setup(_, { expose }) { expose({ canLeave: async () => true, canSignOut: signOut, stopForSignOut: stop }); return () => h('div', 'Editor') } })
  const router = leaveRouter()
  await router.push('/write/blog/journal'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
  await vi.waitFor(() => expect(wrapper.findComponent(Stub).exists()).toBe(true))
  expect(await Promise.all([...logoutGuards].map(guard => guard()))).toEqual([true])
  expect(stop).not.toHaveBeenCalled()
  expect(logoutHooks.size).toBe(1)
  await Promise.all([...logoutHooks].map(hook => hook()))
  expect(stop).toHaveBeenCalledOnce()
  wrapper.unmount()
  expect(logoutHooks.size).toBe(0)
})

it("applies the site's locale and date format from the settings it loads", async () => {
  vi.mocked(getSettings).mockResolvedValueOnce({ config: { locale: 'de-DE', date_format: 'long' } } as never)
  const Stub = defineComponent({ setup: () => () => h('div', 'Editor') })
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/write/:space?/:category?/:slug?', component: EditorGateway }] })
  await router.push('/write/blog/journal/a-story'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } })
  await vi.waitFor(() => expect(wrapper.findComponent(Stub).exists()).toBe(true))
  expect([useLocale().locale.value, useLocale().dateFormat.value]).toEqual(['de-DE', 'long'])
  wrapper.unmount(); useLocale().setSiteConfig({ locale: null, date_format: null })
})

const LegacyStub = defineComponent({ name: 'EditorDocument', setup: () => () => h('div', 'Typst editor') })
const gatewayRouter = () => createRouter({ history: createMemoryHistory(), routes: [{ path: '/write/:space?/:category?/:slug?', component: EditorGateway }] })

it('opens a post the visual editor cannot read in the Typst editor', async () => {
  vi.mocked(resolvePostDocument).mockRejectedValue(new HttpError('Body over 4 MiB', 422, 'unsupported_source'))
  const Stub = defineComponent({ name: 'ManagedPostEditor', setup: () => () => h('div', 'Editor') })
  const router = gatewayRouter()
  await router.push('/write/blog/journal/a-story'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub, EditorDocument: LegacyStub } } }); await flushPromises()
  await vi.waitFor(() => expect(wrapper.findComponent(LegacyStub).exists()).toBe(true))
  expect(wrapper.findComponent(Stub).exists()).toBe(false)
  expect(wrapper.find('[role="alert"]').exists()).toBe(false)
  expect(wrapper.text()).not.toContain('4 MiB')
  wrapper.unmount()
})

it('still shows other resolve errors', async () => {
  vi.mocked(resolvePostDocument).mockRejectedValue(new HttpError('Server error', 500))
  const Stub = defineComponent({ name: 'ManagedPostEditor', setup: () => () => h('div', 'Editor') })
  const router = gatewayRouter()
  await router.push('/write/blog/journal/a-story'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub, EditorDocument: LegacyStub } } }); await flushPromises()
  await vi.waitFor(() => expect(wrapper.find('[role="alert"]').text()).toBe('Server error'))
  expect(wrapper.findComponent(LegacyStub).exists()).toBe(false)
  expect(wrapper.findComponent(Stub).exists()).toBe(false)
  wrapper.unmount()
})

it('a later post that opens normally leaves the Typst editor', async () => {
  vi.mocked(resolvePostDocument).mockRejectedValueOnce(new HttpError('Body over 4 MiB', 422, 'unsupported_source'))
  const Stub = defineComponent({ name: 'ManagedPostEditor', setup(_, { expose }) { expose({ canLeave: async () => true }); return () => h('div', 'Editor') } })
  const router = gatewayRouter()
  await router.push('/write/blog/journal/a-story'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub, EditorDocument: LegacyStub } } }); await flushPromises()
  await vi.waitFor(() => expect(wrapper.findComponent(LegacyStub).exists()).toBe(true))
  await router.push('/write/blog/journal/another'); await flushPromises()
  await vi.waitFor(() => expect(wrapper.findComponent(Stub).exists()).toBe(true))
  expect(wrapper.findComponent(LegacyStub).exists()).toBe(false)
  wrapper.unmount()
})

it('moves between notes in one space without reloading the space', async () => {
  vi.mocked(getSpace).mockResolvedValue({ slug: 'notes', name: 'Notes', space_type: 'notes' } as never)
  const keys: unknown[] = []
  const Counting = defineComponent({ name: 'EditorDocument', setup() { keys.push(getCurrentInstance()!.vnode.key); return () => h('div', 'Typst editor') } })
  const router = gatewayRouter()
  await router.push('/write/notes/ideas/first'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { EditorDocument: Counting } } }); await flushPromises()
  await vi.waitFor(() => expect(keys).toHaveLength(1))
  await router.push('/write/notes/ideas/second'); await nextTick()
  expect(wrapper.text()).not.toContain('Loading article…')
  await flushPromises()
  expect(wrapper.text()).not.toContain('Loading article…')
  await vi.waitFor(() => expect(keys).toHaveLength(2))
  expect(getSpace).toHaveBeenCalledTimes(1)
  expect(keys[0]).toBeTruthy()
  expect(keys[1]).toBeTruthy()
  expect(keys[1]).not.toBe(keys[0])
  wrapper.unmount()
})

it('reloads the space when a note route moves to another space', async () => {
  vi.mocked(getSpace).mockImplementation(async name => ({ slug: name, name, space_type: 'notes' }) as never)
  const router = gatewayRouter()
  await router.push('/write/notes/ideas/first'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { EditorDocument: LegacyStub } } }); await flushPromises()
  await vi.waitFor(() => expect(wrapper.findComponent(LegacyStub).exists()).toBe(true))
  await router.push('/write/journal/ideas/first'); await flushPromises()
  await vi.waitFor(() => expect(getSpace).toHaveBeenLastCalledWith('journal'))
  expect(getSpace).toHaveBeenCalledTimes(2)
  await vi.waitFor(() => expect(wrapper.findComponent(LegacyStub).exists()).toBe(true))
  wrapper.unmount()
})

it('shows the error state when the Typst editor fails to load', async () => {
  vi.mocked(getSpace).mockResolvedValue({ slug: 'notes', name: 'Notes', space_type: 'notes' } as never)
  typstChunk.fails = true
  const router = gatewayRouter()
  await router.push('/write/notes/ideas/first'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router] } }); await flushPromises()
  await vi.waitFor(() => expect(wrapper.find('[role="alert"]').exists()).toBe(true))
  expect(wrapper.text()).not.toContain('Typst editor')
  const retry = wrapper.findAll('button').find(button => button.text() === 'Retry')
  expect(retry).toBeDefined()
  typstChunk.fails = false
  await retry!.trigger('click'); await flushPromises()
  await vi.waitFor(() => expect(wrapper.text()).toContain('Typst editor'))
  expect(wrapper.find('[role="alert"]').exists()).toBe(false)
  wrapper.unmount()
})

it('shows that a note is not found in place of the editor', async () => {
  vi.mocked(getSpace).mockResolvedValue({ slug: 'notes', name: 'Notes', space_type: 'notes' } as never)
  const router = gatewayRouter()
  await router.push('/write/notes/ideas/hidden'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { EditorDocument: LegacyStub } } }); await flushPromises()
  await vi.waitFor(() => expect(wrapper.findComponent(LegacyStub).exists()).toBe(true))
  wrapper.getComponent(LegacyStub).vm.$emit('missing', 'Post not found'); await nextTick()
  expect(wrapper.findComponent(LegacyStub).exists()).toBe(false)
  expect(wrapper.get('[role="alert"]').text()).toBe('Post not found')
  await router.push('/write/notes/ideas/first'); await flushPromises()
  await vi.waitFor(() => expect(wrapper.findComponent(LegacyStub).exists()).toBe(true))
  expect(wrapper.find('[role="alert"]').exists()).toBe(false)
  wrapper.unmount()
})

it('shows no Typst editor without a user', async () => {
  vi.mocked(getSpace).mockResolvedValue({ slug: 'notes', name: 'Notes', space_type: 'notes' } as never)
  user.current.value = null
  const router = gatewayRouter()
  await router.push('/write/notes/ideas/first'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { EditorDocument: LegacyStub } } }); await flushPromises()
  await vi.waitFor(() => expect(wrapper.text()).not.toContain('Loading article…'))
  expect(getSpace).toHaveBeenCalled()
  expect(wrapper.findComponent(LegacyStub).exists()).toBe(false)
  wrapper.unmount()
})

it.each([['the space', 'space'], ['the post', 'post']])('a session that ended before %s loaded shows the signed-out header, not an error', async (_, failing) => {
  if (failing === 'space') vi.mocked(getSpace).mockRejectedValueOnce(new SignedOutError())
  else vi.mocked(resolvePostDocument).mockRejectedValueOnce(new SignedOutError())
  vi.stubGlobal('open', vi.fn())
  const Stub = defineComponent({ name: 'ManagedPostEditor', setup: () => () => h('div', 'Editor') })
  const router = gatewayRouter()
  await router.push('/write/blog/journal/a-story'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router, createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
  await vi.waitFor(() => expect(wrapper.text()).not.toContain('Loading article…'))
  expect(wrapper.find('.save-status').text()).toBe('You are signed out. Sign in again to save.')
  expect(wrapper.text()).not.toContain('Your session has ended')
  // The signed-out page stands in for the post page, so a later 401 keeps it open too.
  expect(await sessionEnds()).toEqual([])
  expect(wrapper.findAll('button').map(button => button.text())).not.toContain('Retry')
  await wrapper.findAll('button').find(button => button.text() === 'Sign in')!.trigger('click')
  expect(window.open).toHaveBeenCalledExactlyOnceWith(`${import.meta.env.BASE_URL}login`, '_blank', 'noopener')
  // Someone else signing in elsewhere leaves the page signed out.
  signedIn.id = '8'
  window.dispatchEvent(new Event('focus')); await flushPromises()
  expect(wrapper.findComponent(Stub).exists()).toBe(false)
  expect(wrapper.find('.save-status').text()).toBe('You are signed out. Sign in again to save.')
  // The same author signing back in opens the post.
  signedIn.id = '7'
  window.dispatchEvent(new Event('focus')); await flushPromises()
  await vi.waitFor(() => expect(wrapper.findComponent(Stub).exists()).toBe(true))
  wrapper.unmount(); vi.unstubAllGlobals()
})

it.each([['a note', 'notes', '/write/notes/ideas/first'], ['a wiki page', 'wiki', '/write/wiki/pages/first']])('a 401 while %s is open in the Typst editor sends the author to sign in', async (_, type, path) => {
  vi.mocked(getSpace).mockResolvedValue({ slug: type, name: type, space_type: type } as never)
  const router = gatewayRouter()
  await router.push(path); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { EditorDocument: LegacyStub } } }); await flushPromises()
  await vi.waitFor(() => expect(wrapper.findComponent(LegacyStub).exists()).toBe(true))
  expect(await sessionEnds()).toEqual([['/login']])
  wrapper.unmount()
})

it('a 401 while a post the visual editor cannot read is open sends the author to sign in', async () => {
  vi.mocked(resolvePostDocument).mockRejectedValue(new HttpError('Body over 4 MiB', 422, 'unsupported_source'))
  const router = gatewayRouter()
  await router.push('/write/blog/journal/a-story'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { EditorDocument: LegacyStub } } }); await flushPromises()
  await vi.waitFor(() => expect(wrapper.findComponent(LegacyStub).exists()).toBe(true))
  expect(await sessionEnds()).toEqual([['/login']])
  wrapper.unmount()
})

it('leaves deleting categories out of the article\'s categories but keeps the one it is in', async () => {
  listedCategories.current = [
    { slug: 'travel', name: 'Travel', deleting: true },
    { slug: 'journal', name: 'Journal', deleting: true },
    { slug: 'general', name: 'General' },
  ]
  const Stub = defineComponent({ props: ['categories', 'category'], setup() { return () => h('div') } })
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/write/:space?/:category?/:slug?', component: EditorGateway }] })
  await router.push('/write/blog/journal/a-story'); await router.isReady()
  const wrapper = mount(RouterView, { global: { plugins: [router], stubs: { ManagedPostEditor: Stub } } }); await flushPromises()
  await vi.waitFor(() => expect(wrapper.findComponent(Stub).exists()).toBe(true))
  expect((wrapper.findComponent(Stub).props('categories') as { slug: string }[]).map(c => c.slug)).toEqual(['journal', 'general'])
  wrapper.unmount()
})
