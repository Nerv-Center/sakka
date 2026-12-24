import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createRouter, createWebHistory, RouterView } from 'vue-router'
import { defineComponent, h } from 'vue'
import en from '@/i18n/locales/en.json'
import { HttpError, SignedOutError } from '@/api/http-error'
import { useAuth } from '@/composables/useAuth'
import { createsMissingNote, newNoteRoute, noteRoute } from '@/utils/note-paths'
import Badge from '@/components/ui/Badge.vue'
import PublishingBlock from '@/components/editor/PublishingBlock.vue'
import { usePostEditor } from './usePostEditor'

const { getPost, updatePost, deletePost, createCategory } = vi.hoisted(() => ({ getPost: vi.fn(), deletePost: vi.fn(), updatePost: vi.fn(), createCategory: vi.fn() }))
vi.mock('@/api/client', async importOriginal => ({
  ...await importOriginal<typeof import('@/api/client')>(),
  getPost, updatePost, deletePost, createCategory,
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
  const router = createRouter({ history: createWebHistory(), routes: [{ path: '/', component: { render: () => null } }, { path: '/write/:space/:category/:slug', component: Editor }, { path: '/s/:space/posts', component: { render: () => null } }, { path: '/login', component: { render: () => null } }, { path: '/posts', component: { render: () => null } }] })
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

it.each([
  ['a blocked note', false, false], ['a blocked note', false, true],
  ['a blocked note that was made a draft', true, false], ['a blocked note that was made a draft', true, true],
])('saves a complete new time for %s and closes it when that hides it (draft %s, hidden %s)', async (_, draft, hidden) => {
  const post = {
    slug: 'due', title: 'Due', date: '2026-10-27', tags: [], draft, body: 'Text', visibility: 'public',
    publish_at: '2026-10-27T09:00:00Z', schedule_blocked: true,
  }
  getPost.mockReset().mockResolvedValueOnce(post)
  if (hidden) getPost.mockRejectedValue(new HttpError('Post not found', 404))
  else getPost.mockResolvedValue(post)
  updatePost.mockReset().mockResolvedValue({ slug: 'due' })
  const { missing, editor, router, wrapper } = await open(noteRoute('notes', 'ideas', 'due'))
  expect(wrapper.text()).toContain('Schedule blocked')

  vi.useFakeTimers()
  try {
    const input = wrapper.get<HTMLInputElement>('input[type="datetime-local"]')
    input.element.focus()
    await input.setValue('2100-01-01T09:30')
    await vi.advanceTimersByTimeAsync(5000)
    expect(updatePost).not.toHaveBeenCalled()
    input.element.blur()
    await vi.advanceTimersByTimeAsync(5000)
  } finally { vi.useRealTimers() }
  await flushPromises()
  const time = new Date('2100-01-01T09:30').toISOString()
  expect(updatePost).toHaveBeenCalledExactlyOnceWith('notes', 'ideas', 'due', expect.objectContaining({ draft: false, publish_at: time }))
  expect([router.currentRoute.value.path, history.state.saved]).toEqual(hidden ? ['/s/notes/posts', true] : ['/write/notes/ideas/due', undefined])
  if (!hidden) expect([editor.postStatus.value, editor.scheduleBlocked.value, editor.isDirty.value]).toEqual(['scheduled', false, false])
  expect(missing).not.toHaveBeenCalled()
})

it.each([['an earlier day', '2026-10-20T09:30'], ['a half-typed year', '0020-01-01T09:30'], ['the same time', null]])('saves a blocked draft note with %s as the draft it is', async (_, entered) => {
  const stored = '2026-10-27T09:00:00Z'
  getPost.mockReset().mockResolvedValue({
    slug: 'due', title: 'Due', date: '2026-10-27', tags: [], draft: true, body: 'Text', visibility: 'public', publish_at: stored, schedule_blocked: true,
  })
  updatePost.mockReset().mockResolvedValue({ slug: 'due' })
  const { editor, router, wrapper } = await open(noteRoute('notes', 'ideas', 'due'))
  const input = wrapper.get<HTMLInputElement>('input[type="datetime-local"]')
  const shown = input.element.value

  vi.useFakeTimers()
  try {
    input.element.focus()
    await input.setValue(entered ?? '2100-01-01T09:30')
    if (!entered) await input.setValue(shown)
    editor.title.value = 'Edited'
    input.element.blur()
    await vi.advanceTimersByTimeAsync(5000)
  } finally { vi.useRealTimers() }
  await flushPromises()
  expect(updatePost).toHaveBeenCalledExactlyOnceWith('notes', 'ideas', 'due', expect.objectContaining({ title: 'Edited', draft: true, publish_at: stored }))
  expect([input.element.value, editor.scheduleBlocked.value, editor.isDirty.value]).toEqual([shown, true, false])
  expect(router.currentRoute.value.path).toBe('/write/notes/ideas/due')
})

it('puts the writer back where they typed after the block ended', async () => {
  const post = {
    slug: 'due', title: 'Due', date: '2026-10-27', tags: [], draft: false, body: 'Text', visibility: 'public',
    publish_at: '2026-10-27T09:00:00Z', schedule_blocked: true, limited_editing: true,
  }
  getPost.mockReset().mockResolvedValue(post)
  let answer!: (saved: { slug: string }) => void
  updatePost.mockReset().mockReturnValue(new Promise(resolve => { answer = resolve }))
  const { editor, wrapper } = await open(noteRoute('notes', 'ideas', 'due'))
  const field = wrapper.get<HTMLInputElement>('input[type="text"]:not([disabled])').element
  editor.publishAt.value = '2100-01-01T09:30:00.000Z'
  field.focus()
  editor.updatePublished()
  await flushPromises()
  expect(editor.endingBlock.value).toBe(true)
  // The browser takes the focus from a part of the page that takes no input.
  field.blur()
  answer({ slug: 'due' })
  await flushPromises()
  expect(editor.endingBlock.value).toBe(false)
  expect(document.activeElement).toBe(field)
})

it.each([['a scheduled', '2099-01-01T00:00:00Z'], ['a published', null]])('waits for a complete time in the time field of %s note', async (_, stored) => {
  getPost.mockReset().mockResolvedValue({
    slug: 'due', title: 'Due', date: '2026-10-27', tags: [], draft: false, body: 'Text', visibility: 'public', publish_at: stored,
  })
  updatePost.mockReset().mockResolvedValue({ slug: 'due' })
  const { router, wrapper } = await open(noteRoute('notes', 'ideas', 'due'))

  vi.useFakeTimers()
  try {
    const input = wrapper.get<HTMLInputElement>('input[type="datetime-local"]')
    input.element.focus()
    for (const value of ['2100-01-01T09:30', '', '2100-01-02T09:30']) {
      await input.setValue(value)
      await vi.advanceTimersByTimeAsync(5000)
    }
    expect(updatePost).not.toHaveBeenCalled()
    input.element.blur()
    await vi.advanceTimersByTimeAsync(5000)
  } finally { vi.useRealTimers() }
  await flushPromises()
  const time = new Date('2100-01-02T09:30').toISOString()
  expect(updatePost).toHaveBeenCalledExactlyOnceWith('notes', 'ideas', 'due', expect.objectContaining({ draft: false, publish_at: time }))
  expect(router.currentRoute.value.path).toBe('/write/notes/ideas/due')
})

it.each([
  ['a blocked', true, true], ['a blocked', true, false], ['a scheduled', false, false],
])('keeps the last complete time of %s note while the time field is incomplete (blocked %s, draft %s)', async (_, blocked, draft) => {
  const stored = blocked ? '2026-10-27T09:00:00Z' : '2099-01-01T00:00:00Z'
  getPost.mockReset().mockResolvedValue({
    slug: 'due', title: 'Due', date: '2026-10-27', tags: [], draft, body: 'Text', visibility: 'public', publish_at: stored, schedule_blocked: blocked,
  })
  updatePost.mockReset().mockRejectedValueOnce(new Error('offline')).mockResolvedValue({ slug: 'due' })
  const { editor, wrapper } = await open(noteRoute('notes', 'ideas', 'due'))
  const input = wrapper.get<HTMLInputElement>('input[type="datetime-local"]')
  let incomplete = true
  Object.defineProperty(input.element, 'validity', { get: () => ({ badInput: incomplete }) })

  vi.useFakeTimers()
  try {
    input.element.focus()
    await input.setValue('')
    editor.title.value = 'Edited'
    input.element.blur()
    await vi.advanceTimersByTimeAsync(3000)
    expect(updatePost).toHaveBeenCalledExactlyOnceWith('notes', 'ideas', 'due', expect.objectContaining({ title: 'Edited', draft, publish_at: stored }))
    const copies = Array.from({ length: localStorage.length }, (_, i) => localStorage.getItem(localStorage.key(i)!)!).filter(value => value.includes('Edited'))
    expect(copies.map(copy => JSON.parse(copy))).toEqual([expect.objectContaining({ publishAt: stored })])
    if (draft) editor.saveDraft()
    else editor.updatePublished()
    await vi.advanceTimersByTimeAsync(0)
    expect(updatePost).toHaveBeenCalledTimes(2)
    expect(updatePost).toHaveBeenLastCalledWith('notes', 'ideas', 'due', expect.objectContaining({ draft, publish_at: stored }))

    incomplete = false
    await input.setValue('')
    expect(editor.publishAt.value).toBeNull()
  } finally { vi.useRealTimers() }
})

describe('a page that loses its publication time', () => {
  const later = '2099-01-01T00:00:00Z'
  const stored = (fields: Record<string, unknown>) => ({
    slug: 'due', title: 'Due', date: '2026-10-27', tags: [], draft: false, body: 'Text', visibility: 'public', publish_at: later, ...fields,
  })
  type Page = Awaited<ReturnType<typeof open>>
  const field = ({ wrapper }: Page) => wrapper.get<HTMLInputElement>('input[type="datetime-local"]')
  const clear = ({ wrapper }: Page) => wrapper.findAll('button').find(button => button.text() === 'Clear schedule')!.trigger('click')
  /** Empties the field and leaves it. */
  async function empty(page: Page) {
    field(page).element.focus()
    await field(page).setValue('')
    field(page).element.blur()
  }
  async function load(fields: Record<string, unknown> = {}, space = 'notes') {
    getPost.mockReset().mockResolvedValue(stored(fields))
    return open(noteRoute(space, 'ideas', 'due'))
  }
  const sent = () => updatePost.mock.calls.map(([,,, data]) => [data.draft, data.publish_at])
  beforeEach(() => { updatePost.mockReset().mockResolvedValue({ slug: 'due' }); vi.useFakeTimers() })
  afterEach(() => { vi.useRealTimers() })

  it.each([['notes', 'the field', empty], ['notes', 'the button', clear], ['wiki', 'the field', empty], ['wiki', 'the button', clear]])(
    'becomes a draft when it was scheduled (%s, with %s)', async (space, _, remove) => {
      const page = await load({}, space)
      await remove(page)
      expect(page.wrapper.text()).toContain('Draft')
      await vi.advanceTimersByTimeAsync(5000)
      expect(sent()).toEqual([[true, '']])
      expect([page.editor.postStatus.value, page.editor.isDirty.value]).toEqual(['draft', false])
    })

  it('stays public when its time is over', async () => {
    const page = await load({ publish_at: '2026-10-01T09:00:00Z' })
    await clear(page)
    await vi.advanceTimersByTimeAsync(5000)
    expect(sent()).toEqual([[false, '']])
    expect(page.editor.postStatus.value).toBe('published')
  })

  it('becomes an ordinary draft when its author ends a blocked schedule', async () => {
    const page = await load({ publish_at: '2026-10-01T09:00:00Z', schedule_blocked: true })
    await empty(page)
    await vi.advanceTimersByTimeAsync(5000)
    expect(sent()).toEqual([[true, '']])
    expect([page.editor.postStatus.value, page.editor.scheduleBlocked.value]).toEqual(['draft', false])
  })

  it('becomes a draft also when it was scheduled in this page', async () => {
    const page = await load({ publish_at: null })
    await field(page).setValue('2099-02-01T09:30')
    await vi.advanceTimersByTimeAsync(5000)
    await clear(page)
    await vi.advanceTimersByTimeAsync(5000)
    expect(sent()).toEqual([[false, new Date('2099-02-01T09:30').toISOString()], [true, '']])
  })

  it('keeps its schedule when the time is put back before the save, and is a draft when it is removed again', async () => {
    const page = await load()
    const shown = field(page).element.value
    field(page).element.focus()
    await field(page).setValue('')
    await field(page).setValue(shown)
    expect([page.editor.postStatus.value, new Date(page.editor.publishAt.value!).getTime()]).toEqual(['scheduled', Date.parse(later)])
    await field(page).setValue('')
    field(page).element.blur()
    await vi.advanceTimersByTimeAsync(5000)
    expect(sent()).toEqual([[true, '']])
    await field(page).setValue(shown)
    await vi.advanceTimersByTimeAsync(5000)
    expect(sent().every(([draft]) => draft)).toBe(true)
    expect(page.editor.postStatus.value).toBe('draft')
  })

  /** Closes the tab, which runs nothing more, and opens the page again as the server has it now. */
  async function reopen(page: Page, now: Record<string, unknown>, space?: string) {
    window.dispatchEvent(new Event('pagehide'))
    const copy = { ...localStorage }
    page.wrapper.unmount()
    await vi.advanceTimersByTimeAsync(0)
    localStorage.clear()
    updatePost.mockClear()
    for (const [key, value] of Object.entries(copy)) localStorage.setItem(key, value)
    return load(now, space)
  }

  it.each([['is still scheduled', {}], ['was saved as a draft already', { draft: true, publish_at: null }]])('becomes a draft when the tab was closed before the save and the page %s', async (_, now) => {
    const page = await load()
    field(page).element.focus()
    await field(page).setValue('')
    const again = await reopen(page, now)
    if (again.editor.pendingDraft.value) again.editor.draftAutosave.restoreDraft()
    await vi.advanceTimersByTimeAsync(5000)
    expect(sent().map(([draft]) => draft)).toEqual(sent().map(() => true))
    expect(again.editor.postStatus.value).toBe('draft')
  })

  it.each([['at its time', later, '2099-01-02T00:00:00Z'], ['with another time', '2026-10-01T09:00:00Z', null]])('takes the text of the copy but stays public when it was published %s before the page was opened again', async (_, time, now) => {
    const page = await load()
    field(page).element.focus()
    await field(page).setValue('')
    page.editor.title.value = 'Edited'
    if (now) vi.setSystemTime(now)
    const again = await reopen(page, { publish_at: time })
    if (again.editor.pendingDraft.value) again.editor.draftAutosave.restoreDraft()
    await vi.advanceTimersByTimeAsync(5000)
    expect(updatePost).toHaveBeenCalledExactlyOnceWith('notes', 'ideas', 'due', expect.objectContaining({ title: 'Edited', draft: false }))
    expect(again.editor.postStatus.value).toBe('published')
  })

  it.each([
    ['notes', later, null, null], ['notes', 'soon', null, null], ['wiki', later, '2026-10-01T09:00:00Z', '2026-10-01T09:00:00Z'],
    ['notes', '2026-10-01T09:00:00Z', null, '2026-10-01T09:00:00Z'], ['notes', later, '2099-06-01T00:00:00Z', later], ['blog', later, null, later],
  ])('takes a copy in %s with the time %s for a page with the time %s', async (space, copied, time, taken) => {
    const page = await load({ publish_at: copied }, space)
    page.editor.title.value = 'Edited'
    const again = await reopen(page, { publish_at: time }, space)
    if (again.editor.pendingDraft.value) again.editor.draftAutosave.restoreDraft()
    expect([again.editor.title.value, again.editor.publishAt.value]).toEqual(['Edited', taken])
  })

  it.each([[later, 'scheduled'], ['2026-10-01T09:00:00Z', 'published']])('keeps the time %s that the page was given after a copy without a time', async (time, status) => {
    const page = await load({ publish_at: null })
    page.editor.title.value = 'Edited'
    const again = await reopen(page, { publish_at: time })
    if (again.editor.pendingDraft.value) again.editor.draftAutosave.restoreDraft()
    await vi.advanceTimersByTimeAsync(5000)
    expect(again.editor.postStatus.value).toBe(status)
    expect(updatePost).toHaveBeenCalledExactlyOnceWith('notes', 'ideas', 'due', expect.objectContaining({ title: 'Edited', draft: false, publish_at: time }))
  })

  it('stays a draft when a copy from before is restored', async () => {
    const page = await load({ publish_at: null })
    page.editor.title.value = 'Edited'
    const again = await reopen(page, { publish_at: null, draft: true })
    again.editor.draftAutosave.restoreDraft()
    await vi.advanceTimersByTimeAsync(5000)
    expect(updatePost).toHaveBeenCalledExactlyOnceWith('notes', 'ideas', 'due', expect.objectContaining({ title: 'Edited', draft: true }))
  })

  it('leaves no copy without the time when the time is put back before the tab is closed', async () => {
    const time = '2099-01-01T00:00:00.000Z'
    const page = await load({ publish_at: time })
    const shown = field(page).element.value
    field(page).element.focus()
    await field(page).setValue('')
    await vi.advanceTimersByTimeAsync(5000)
    expect(localStorage).toHaveLength(1)
    await field(page).setValue(shown)
    const again = await reopen(page, { publish_at: time })
    await vi.advanceTimersByTimeAsync(5000)
    expect([again.editor.publishAt.value, again.editor.postStatus.value, sent()]).toEqual([time, 'scheduled', []])
  })

  it.each(['2000-01-01', '2026-12-01T09:00:00', 'soon'])('becomes a draft when its stored time %s cannot be read', async (text) => {
    const page = await load({ publish_at: text })
    expect(page.wrapper.text()).toContain('Invalid publish time')
    expect(page.wrapper.text()).not.toContain('Published')
    await clear(page)
    await vi.advanceTimersByTimeAsync(5000)
    expect(sent()).toEqual([[true, '']])
    expect(page.editor.postStatus.value).toBe('draft')
  })

  it('keeps an article blocked when an administrator empties the field and saves', async () => {
    const time = '2099-10-01T09:00:00Z'
    const page = await load({ publish_at: time, schedule_blocked: true, limited_editing: true }, 'blog')
    const label = () => page.wrapper.getComponent(Badge).text()
    const before = label()
    expect(before).toContain('Schedule blocked')
    await empty(page)
    expect(label()).toBe(before)
    page.editor.updatePublished()
    await vi.advanceTimersByTimeAsync(0)
    expect(sent()).toEqual([[false, time]])
    expect(label()).toBe(before)
  })

  it.each([false, true])('keeps saying Schedule blocked to an administrator who empties the field (draft %s)', async (draft) => {
    const time = '2026-10-01T09:00:00Z'
    const page = await load({ publish_at: time, schedule_blocked: true, limited_editing: true, draft })
    const label = () => page.wrapper.getComponent(Badge).text()
    const before = label()
    expect(before).toContain('Schedule blocked')
    await empty(page)
    expect(label()).toBe(before)
    await vi.advanceTimersByTimeAsync(5000)
    expect(sent()).toEqual([[draft, time]])
    expect(label()).toBe(before)
  })

  describe('when the writer leaves before the save', () => {
    const elsewhere = noteRoute('notes', 'ideas', 'other')
    function answerLater() {
      let answer!: (saved: { slug: string }) => void
      let refuse!: (reason: Error) => void
      updatePost.mockReturnValueOnce(new Promise((resolve, reject) => { answer = resolve; refuse = reject }))
      return { answer, refuse }
    }
    const path = (page: Page) => page.router.currentRoute.value.path

    it.each([['another note', elsewhere], ['the list', '/s/notes/posts']])('saves the draft before %s opens', async (_, target) => {
      const page = await load()
      const { answer } = answerLater()
      await empty(page)
      const going = page.router.push(target)
      await vi.advanceTimersByTimeAsync(0)
      expect([sent(), path(page)]).toEqual([[[true, '']], '/write/notes/ideas/due'])
      answer({ slug: 'due' })
      await going
      expect(path(page)).toBe(typeof target === 'string' ? target : '/write/notes/ideas/other')
      expect(updatePost).toHaveBeenCalledOnce()
    })

    it('waits for a save that runs and then saves the draft', async () => {
      const page = await load()
      const { answer } = answerLater()
      page.editor.title.value = 'Edited'
      page.editor.updatePublished()
      await empty(page)
      const going = page.router.push(elsewhere)
      await vi.advanceTimersByTimeAsync(0)
      expect(sent()).toEqual([[false, later]])
      answer({ slug: 'due' })
      await going
      expect(sent()).toEqual([[false, later], [true, '']])
      expect(path(page)).toBe('/write/notes/ideas/other')
    })

    it('stays on the page with the error when the save fails', async () => {
      const page = await load()
      updatePost.mockRejectedValue(new Error('offline'))
      await empty(page)
      await page.router.push(elsewhere)
      expect([path(page), page.editor.error.value]).toEqual(['/write/notes/ideas/due', 'offline'])
      page.editor.title.value = ''
      await page.router.push(elsewhere)
      expect([path(page), page.editor.error.value]).toEqual(['/write/notes/ideas/due', 'No title'])
      page.editor.title.value = 'Due'
      updatePost.mockResolvedValue({ slug: 'due' })
      await page.router.push(elsewhere)
      expect(path(page)).toBe('/write/notes/ideas/other')
    })

    it('opens the sign-in page once the session has ended, and keeps the copy as a draft', async () => {
      const page = await load()
      // The sign-in page opens from a router that is loaded first.
      updatePost.mockImplementation(async () => { setTimeout(() => { void page.router.push('/login') }); throw new SignedOutError() })
      await empty(page)
      await page.router.push(elsewhere)
      await vi.advanceTimersByTimeAsync(5000)
      expect([path(page), updatePost.mock.calls.length]).toEqual(['/login', 1])
      const copies = Object.values({ ...localStorage }).map(copy => JSON.parse(copy as string))
      expect(copies).toEqual([expect.objectContaining({ draft: true, publishAt: null })])
    })

    it.each([
      ['401', new SignedOutError()], ['403', new HttpError('Access denied', 403)], ['404', new HttpError('Post not found', 404)],
    ])('shows the error on the first attempt and leaves on the next when the save is refused with %s', async (_, refusal) => {
      const page = await load()
      updatePost.mockRejectedValue(refusal)
      await empty(page)
      await page.router.push(elsewhere)
      expect([path(page), page.editor.error.value]).toEqual(['/write/notes/ideas/due', refusal.message])
      await page.router.push(elsewhere)
      expect([path(page), updatePost.mock.calls.length]).toEqual(['/write/notes/ideas/other', 1])
      const copies = Object.values({ ...localStorage }).map(copy => JSON.parse(copy as string))
      expect(copies).toEqual([expect.objectContaining({ draft: true, publishAt: null })])
    })

    it('stays when two pages are chosen before the save is refused', async () => {
      const page = await load()
      const { refuse } = answerLater()
      await empty(page)
      const first = page.router.push(elsewhere)
      await vi.advanceTimersByTimeAsync(0)
      expect(updatePost).toHaveBeenCalledOnce()
      const going = [first, page.router.push('/s/notes/posts')]
      await vi.advanceTimersByTimeAsync(0)
      refuse(new HttpError('Access denied', 403))
      await Promise.all(going)
      expect([path(page), page.editor.error.value]).toEqual(['/write/notes/ideas/due', 'Access denied'])
      await page.router.push(elsewhere)
      expect([path(page), updatePost.mock.calls.length]).toEqual(['/write/notes/ideas/other', 1])
    })

    it.each(['after', 'during'])('saves again before leaving when the form was changed %s the refused save', async (when) => {
      const page = await load()
      const { refuse } = answerLater()
      page.editor.cover.value = '/gone.png'
      await clear(page)
      await vi.advanceTimersByTimeAsync(0)
      if (when === 'during') page.editor.cover.value = null
      refuse(new HttpError('Media file not found', 404))
      await vi.advanceTimersByTimeAsync(0)
      if (when === 'after') {
        await page.router.push(elsewhere)
        expect(path(page)).toBe('/write/notes/ideas/due')
        page.editor.cover.value = null
      }
      await page.router.push(elsewhere)
      expect(sent()).toEqual([[true, ''], [true, '']])
      expect(path(page)).toBe('/write/notes/ideas/other')
    })

    it('shows the error of an automatic save again on the first attempt', async () => {
      const page = await load()
      updatePost.mockRejectedValue(new SignedOutError())
      await clear(page)
      await vi.advanceTimersByTimeAsync(0)
      expect(updatePost).toHaveBeenCalledOnce()
      page.editor.error.value = ''
      await page.router.push('/login')
      expect([path(page), page.editor.error.value]).toEqual(['/write/notes/ideas/due', new SignedOutError().message])
      await page.router.push('/login')
      expect([path(page), updatePost.mock.calls.length]).toEqual(['/login', 1])
    })

    it.each([[409], [413], [422], [500], [503]])('saves again on each attempt when the save fails with %s', async (status) => {
      const page = await load()
      updatePost.mockRejectedValue(new HttpError('Failed', status))
      await empty(page)
      for (const calls of [1, 2, 3]) {
        await page.router.push(elsewhere)
        expect([path(page), page.editor.error.value, updatePost.mock.calls.length]).toEqual(['/write/notes/ideas/due', 'Failed', calls])
      }
    })

    it('stays again when a later save fails for another reason', async () => {
      const page = await load()
      updatePost.mockRejectedValue(new HttpError('Access denied', 403))
      await empty(page)
      await page.router.push(elsewhere)
      updatePost.mockRejectedValue(new HttpError('Failed', 500))
      page.editor.saveDraft()
      await vi.advanceTimersByTimeAsync(0)
      await page.router.push(elsewhere)
      expect([path(page), page.editor.error.value]).toEqual(['/write/notes/ideas/due', 'Failed'])
    })

    it('saves the draft before the user is signed out', async () => {
      const page = await load()
      const steps: string[] = []
      vi.stubGlobal('fetch', vi.fn(async () => { steps.push('signed out'); return new Response('{}') }))
      updatePost.mockImplementation(async () => { steps.push('saved'); return { slug: 'due' } })
      await empty(page)
      try { await useAuth().logout() } finally { vi.unstubAllGlobals() }
      expect(steps).toEqual(['saved', 'signed out'])
    })

    it('asks before the tab is closed', async () => {
      const page = await load()
      const asks = () => !window.dispatchEvent(new Event('beforeunload', { cancelable: true }))
      expect(asks()).toBe(false)
      page.editor.title.value = 'Edited'
      expect(asks()).toBe(false)
      field(page).element.focus()
      await field(page).setValue('')
      expect(asks()).toBe(true)
      field(page).element.blur()
      await vi.advanceTimersByTimeAsync(5000)
      expect(asks()).toBe(false)
    })

    it('leaves without a save after the page was deleted', async () => {
      const page = await load()
      field(page).element.focus()
      await field(page).setValue('')
      vi.stubGlobal('confirm', () => true)
      deletePost.mockReset().mockResolvedValue(undefined)
      updatePost.mockRejectedValue(new Error('Not found'))
      try { await page.editor.handleDelete() } finally { vi.unstubAllGlobals() }
      expect(deletePost).toHaveBeenCalledOnce()
      expect([sent(), path(page)]).toEqual([[], '/posts'])
    })

    it('saves the draft once when two pages are chosen during a save', async () => {
      const page = await load()
      const { answer } = answerLater()
      page.editor.title.value = 'Edited'
      page.editor.updatePublished()
      await empty(page)
      const going = [page.router.push(elsewhere), page.router.push('/s/notes/posts')]
      await vi.advanceTimersByTimeAsync(0)
      answer({ slug: 'due' })
      await Promise.all(going)
      expect(sent()).toEqual([[false, later], [true, '']])
      expect(path(page)).toBe('/s/notes/posts')
    })

    it('saves an opened copy at once', async () => {
      const page = await load()
      field(page).element.focus()
      await field(page).setValue('')
      await reopen(page, {})
      await vi.advanceTimersByTimeAsync(0)
      expect(sent()).toEqual([[true, '']])
    })
  })

  it('is saved at once after Clear schedule', async () => {
    const page = await load()
    await clear(page)
    await vi.advanceTimersByTimeAsync(0)
    expect(sent()).toEqual([[true, '']])
    await vi.advanceTimersByTimeAsync(5000)
    expect(updatePost).toHaveBeenCalledOnce()
  })

  it('becomes a draft when its time passes while the field is empty', async () => {
    const page = await load()
    field(page).element.focus()
    await field(page).setValue('')
    vi.setSystemTime('2099-01-02T00:00:00Z')
    await vi.advanceTimersByTimeAsync(5000)
    expect(page.wrapper.text()).toContain('Draft')
    field(page).element.blur()
    await vi.advanceTimersByTimeAsync(5000)
    expect(sent()).toEqual([[true, '']])
  })

  it('sends nothing for an article', async () => {
    const page = await load({}, 'blog')
    await clear(page)
    await vi.advanceTimersByTimeAsync(60_000)
    expect(updatePost).not.toHaveBeenCalled()
    expect(page.editor.isDirty.value).toBe(true)
  })
})
