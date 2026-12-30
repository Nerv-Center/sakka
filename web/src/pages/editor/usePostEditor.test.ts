import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createRouter, createWebHistory, RouterView } from 'vue-router'
import { defineComponent, h } from 'vue'
import en from '@/i18n/locales/en.json'
import { HttpError } from '@/api/http-error'
import { useAuth } from '@/composables/useAuth'
import { useEditorState } from '@/composables/useEditorState'
import { createsMissingNote, newNoteRoute, noteRoute } from '@/utils/note-paths'
import { postServer, type PostServer } from '@/utils/post-server-test-fixtures'
import Badge from '@/components/ui/Badge.vue'
import PublishingBlock from '@/components/editor/PublishingBlock.vue'
import { usePostEditor } from './usePostEditor'

const { getPost, updatePost, createCategory } = vi.hoisted(() => ({ getPost: vi.fn(), updatePost: vi.fn(), createCategory: vi.fn() }))
vi.mock('@/api/client', async importOriginal => ({
  ...await importOriginal<typeof import('@/api/client')>(),
  getPost, updatePost, createCategory,
  fetchContributors: async () => ({ contributors: [], last_editor: null }),
  listSpaces: async () => [{ slug: 'notes', name: 'Notes', space_type: 'notes' }, { slug: 'wiki', name: 'Wiki', space_type: 'wiki' }, { slug: 'blog', name: 'Blog', space_type: 'blog' }],
  listCategories: async () => [], listTags: async () => [], listPostsLight: async () => [], listPosts: async () => [], listLibModules: async () => [],
  getPostHistory: async () => [], getSettings: async () => null, getMySpacePermission: async () => ({ can_write: true }),
}))
enableAutoUnmount(afterEach)
beforeEach(() => {
  localStorage.clear()
  useAuth().user.value = { id: 1, username: 'writer', role: 'user' }
  createCategory.mockReset()
  getPost.mockReset().mockRejectedValue(new HttpError('Post not found', 404))
})

async function open(target: Parameters<ReturnType<typeof createRouter>['push']>[0]) {
  const missing = vi.fn()
  let editor!: ReturnType<typeof usePostEditor>
  const Editor = defineComponent({ setup() { editor = usePostEditor(missing); return () => h(PublishingBlock, { zone: 'panel' }) } })
  const router = createRouter({ history: createWebHistory(), routes: [{ path: '/', component: { render: () => null } }, { path: '/write/:space/:category/:slug', component: Editor }, { path: '/s/:space/posts', component: { render: () => null } }] })
  await router.push('/'); await router.push(target)
  const wrapper = mount(RouterView, { attachTo: document.body, global: { plugins: [router, createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  await flushPromises()
  return { missing, editor, router, wrapper }
}

it('says that a post is not found instead of starting a new note', async () => {
  const { missing, editor } = await open(noteRoute('notes', 'ideas', 'hidden'))
  expect(missing.mock.calls).toEqual([['Post not found']])
  expect([editor.title.value, editor.canSave.value]).toEqual(['', false])
  expect(createCategory).not.toHaveBeenCalled()
})

it('starts a new note for a missing daily note that was asked for', async () => {
  const { missing, editor } = await open(newNoteRoute('notes', 'daily', '2026-05-21'))
  expect(missing).not.toHaveBeenCalled()
  expect([editor.title.value, editor.effectiveSlug.value]).toEqual(['May 21, 2026', '2026-05-21'])
  expect(createCategory).toHaveBeenCalledExactlyOnceWith('notes', { name: 'Daily' })
})

it('does not create a note again that was loaded once and is gone after a reload', async () => {
  getPost.mockReset().mockResolvedValueOnce({ slug: 'seen', title: 'Seen', date: '2026-10-27', tags: [], draft: false, body: 'Text', visibility: 'public' })
  const { missing, editor, router } = await open(newNoteRoute('notes', 'ideas', 'seen'))
  expect([missing.mock.calls, editor.title.value]).toEqual([[], 'Seen'])
  expect(createsMissingNote()).toBe(false)
  expect(history.state.current).toBe(router.currentRoute.value.fullPath)
})

let server: PostServer
const answerOf = (...request: Parameters<PostServer['update']>) => server.update(...request)

it('puts the writer back where they typed after the block ended', async () => {
  server = postServer({ publish_at: '2026-10-27T09:00:00Z', schedule_blocked: true, limited_editing: true })
  getPost.mockReset().mockImplementation(server.get)
  let answer!: () => void
  updatePost.mockReset().mockImplementation((...request: Parameters<PostServer['update']>) => new Promise(resolve => { answer = () => resolve(answerOf(...request)) }))
  const { editor, wrapper } = await open(noteRoute('blog', 'ideas', 'due'))
  const field = wrapper.get<HTMLInputElement>('input[type="text"]:not([disabled])').element
  editor.publishAt.value = '2100-01-01T09:30:00.000Z'
  field.focus()
  editor.updatePublished()
  await flushPromises()
  expect(editor.endingBlock.value).toBe(true)
  // The browser takes the focus from a part of the page that takes no input.
  field.blur()
  answer()
  await flushPromises()
  expect(editor.endingBlock.value).toBe(false)
  expect(document.activeElement).toBe(field)
})

it.each([
  ['a blocked', true, true], ['a blocked', true, false], ['a scheduled', false, false],
])('keeps the last complete time of %s article while the time field is incomplete (blocked %s, draft %s)', async (_, blocked, draft) => {
  const stored = blocked ? '2026-10-27T09:00:00Z' : '2099-01-01T00:00:00Z'
  server = postServer({ draft, publish_at: stored, schedule_blocked: blocked })
  getPost.mockReset().mockImplementation(server.get)
  updatePost.mockReset().mockImplementation(answerOf)
  const { editor, wrapper } = await open(noteRoute('blog', 'ideas', 'due'))
  const input = wrapper.get<HTMLInputElement>('input[type="datetime-local"]')
  let incomplete = true
  Object.defineProperty(input.element, 'validity', { get: () => ({ badInput: incomplete }) })
  await input.setValue('')
  editor.title.value = 'Edited'
  if (draft) editor.saveDraft()
  else editor.updatePublished()
  await flushPromises()
  expect(updatePost).toHaveBeenCalledExactlyOnceWith('blog', 'ideas', 'due', expect.objectContaining({ title: 'Edited' }))
  expect([updatePost.mock.calls[0]![3].draft, updatePost.mock.calls[0]![3].publish_at]).toEqual([draft, stored])

  incomplete = false
  await input.setValue('')
  expect(editor.publishAt.value).toBeNull()
})

const later = '2099-01-01T00:00:00Z', passed = '2026-10-01T09:00:00Z'
const stored = (fields: Record<string, unknown>) => ({
  slug: 'due', title: 'Due', date: '2026-10-27', tags: [], draft: false, body: 'Text', visibility: 'public' as const, publish_at: later, ...fields,
})
type Page = Awaited<ReturnType<typeof open>>
async function load(fields: Record<string, unknown> = {}, space = 'notes') {
  server = postServer(stored(fields))
  getPost.mockReset().mockImplementation(server.get)
  return open(noteRoute(space, 'ideas', 'due'))
}
const sent = () => updatePost.mock.calls.map(([,,, data]) => [data.draft, data.publish_at])

/** Closes the tab, which runs nothing more, and opens the page again as the server has it now. */
async function reopen(page: Page, now: Record<string, unknown>, space?: string) {
  window.dispatchEvent(new Event('pagehide'))
  const copy = { ...localStorage }
  page.wrapper.unmount()
  await vi.advanceTimersByTimeAsync(0)
  localStorage.clear()
  updatePost.mockClear()
  for (const [key, value] of Object.entries(copy)) localStorage.setItem(key, value)
  const again = await load(now, space)
  if (again.editor.pendingDraft.value) again.editor.draftAutosave.restoreDraft()
  return again
}

describe('a page with a local copy', () => {
  beforeEach(() => { updatePost.mockReset().mockImplementation(answerOf); vi.useFakeTimers() })
  afterEach(() => { vi.useRealTimers() })

  const states = [
    ['scheduled', { publish_at: later }], ['published', { publish_at: null }], ['published at its time', { publish_at: passed }],
    ['a draft', { draft: true, publish_at: null }], ['unreadable', { publish_at: 'soon' }],
    ['blocked', { publish_at: passed, schedule_blocked: true }], ['blocked with a time to come', { publish_at: later, schedule_blocked: true }],
    ['a blocked draft', { publish_at: passed, schedule_blocked: true, draft: true }],
    ['blocked and of another author', { publish_at: passed, schedule_blocked: true, limited_editing: true }],
  ] as const
  const copies = [[true, null], [true, later], [false, null], [false, passed], [false, '2099-06-01T00:00:00Z']] as const
  it.each(['notes', 'wiki'].flatMap(space => states.flatMap(([name, state]) => copies.map(([draft, time]) => [space, name, draft, time, state] as const))))(
    'in %s that is %s takes the text of a copy, not its draft state %s and time %s', async (space, _, draft, time, state) => {
      const page = await load({}, space)
      page.editor.title.value = 'Edited'
      useEditorState().draft.value = draft
      page.editor.publishAt.value = time
      const again = await reopen(page, state, space)
      const kept = stored(state)
      expect([again.editor.title.value, useEditorState().draft.value, again.editor.publishAt.value]).toEqual(['Edited', kept.draft, kept.publish_at])
      expect(again.editor.scheduleBlocked.value).toBe('schedule_blocked' in state)
      await vi.advanceTimersByTimeAsync(5000)
      expect(updatePost).toHaveBeenCalledExactlyOnceWith(space, 'ideas', 'due', expect.objectContaining({ title: 'Edited' }))
      expect(sent()).toEqual([[kept.draft, kept.publish_at ?? '']])
      expect(again.editor.scheduleBlocked.value).toBe('schedule_blocked' in state)
    })

  it('sends nothing for a copy that differs only in its draft state and time, and removes it', async () => {
    const page = await load()
    useEditorState().draft.value = true
    page.editor.publishAt.value = null
    window.dispatchEvent(new Event('pagehide'))
    expect(localStorage).toHaveLength(1)
    const again = await reopen(page, {})
    await vi.advanceTimersByTimeAsync(5000)
    expect([again.editor.postStatus.value, sent()]).toEqual(['scheduled', []])
    await again.router.push('/s/notes/posts')
    expect(localStorage).toHaveLength(0)
  })

  it('keeps the time that was changed in the copy of an article, which is saved only by a button', async () => {
    const page = await load({ publish_at: null }, 'blog')
    page.editor.title.value = 'Edited'
    page.editor.publishAt.value = later
    const again = await reopen(page, { publish_at: null }, 'blog')
    await vi.advanceTimersByTimeAsync(60_000)
    expect([again.editor.title.value, again.editor.publishAt.value, sent()]).toEqual(['Edited', later, []])
  })
})

describe('the time field of an article', () => {
  const field = ({ wrapper }: Page) => wrapper.get<HTMLInputElement>('input[type="datetime-local"]')
  const label = ({ wrapper }: Page) => wrapper.getComponent(Badge).text()
  beforeEach(() => { updatePost.mockReset().mockImplementation(answerOf); vi.useFakeTimers() })
  afterEach(() => { vi.useRealTimers() })

  it.each([[false, later], [true, passed]])('keeps the post blocked when an administrator empties it and saves (draft %s)', async (draft, time) => {
    const page = await load({ publish_at: time, schedule_blocked: true, limited_editing: true, draft }, 'blog')
    const before = label(page)
    expect(before).toContain('Schedule blocked')
    await field(page).setValue('')
    expect(label(page)).toBe(before)
    if (draft) page.editor.saveDraft()
    else page.editor.updatePublished()
    await vi.advanceTimersByTimeAsync(0)
    expect(sent()).toEqual([[draft, time]])
    expect(label(page)).toBe(before)
  })

  it('sends nothing by itself', async () => {
    const page = await load({}, 'blog')
    await page.wrapper.findAll('button').find(button => button.text() === 'Clear schedule')!.trigger('click')
    await vi.advanceTimersByTimeAsync(60_000)
    expect(updatePost).not.toHaveBeenCalled()
    expect(page.editor.isDirty.value).toBe(true)
  })

  it.each(['2000-01-01', '2026-12-01T09:00:00', 'soon'])('names a stored time %s that cannot be read', async (text) => {
    const page = await load({ publish_at: text }, 'blog')
    expect(label(page)).toBe('Invalid publish time')
  })
})

it('does not retain stale save feedback after a wiki edit', async () => {
  vi.useFakeTimers()
  try {
    vi.setSystemTime(new Date('2032-03-04T10:00:00Z'))
    updatePost.mockReset().mockImplementation(answerOf)

    const { editor } = await load({
      modified: Date.parse('2032-03-04T09:00:00Z'),
      publish_at: null,
    }, 'wiki')

    expect(editor.saveState.value).toBe('saved')
    expect(editor.formattedLastSaved.value).toBe('')

    editor.title.value = 'First revision'
    await vi.advanceTimersByTimeAsync(5000)

    expect(updatePost).toHaveBeenCalledTimes(1)
    expect(editor.saveState.value).toBe('saved')
    const feedback = editor.formattedLastSaved.value
    expect(feedback).not.toBe('')

    await vi.advanceTimersByTimeAsync(115000)
    editor.title.value = 'Second revision'

    expect(editor.isDirty.value).toBe(true)
    expect(editor.saveState.value).toBe('dirty')
    expect(editor.formattedLastSaved.value).toBe('')
    await vi.advanceTimersByTimeAsync(5000)
    expect(updatePost).toHaveBeenCalledTimes(2)
    expect(editor.saveState.value).toBe('saved')
    expect(editor.formattedLastSaved.value).not.toBe('')
  } finally {
    vi.useRealTimers()
  }
})
