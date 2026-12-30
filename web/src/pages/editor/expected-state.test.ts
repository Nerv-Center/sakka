/** A save names the draft state, time and visibility that the editor knows, and the server stores it only while the post has them. */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createRouter, createWebHistory, RouterView } from 'vue-router'
import en from '@/i18n/locales/en.json'
import { HttpError } from '@/api/http-error'
import type { PostFull } from '@/api/types'
import { useAuth } from '@/composables/useAuth'
import { useEditorState } from '@/composables/useEditorState'
import { noteRoute } from '@/utils/note-paths'
import { CHANGED, postServer, type PostServer } from '@/utils/post-server-test-fixtures'
import { localTimeValue } from '@/utils/publication-date'
import { usePostEditor } from './usePostEditor'

const { getPost, updatePost, createPost, contributors } = vi.hoisted(() => ({
  getPost: vi.fn(), updatePost: vi.fn(), createPost: vi.fn(), contributors: vi.fn(async (..._: unknown[]) => ({ contributors: [], last_editor: null })),
}))
vi.mock('@/api/client', async importOriginal => ({
  ...await importOriginal<typeof import('@/api/client')>(),
  getPost, updatePost, createPost, getMySpacePermission: async () => ({ can_write: true }),
  listSpaces: async () => ['blog', 'notes', 'wiki'].map(slug => ({ slug, name: slug, space_type: slug })),
  listCategories: async () => [], listTags: async () => [], listPostsLight: async () => [], listPosts: async () => [], listLibModules: async () => [],
  getPostHistory: async () => [], fetchContributors: contributors, getSettings: async () => null,
}))
enableAutoUnmount(afterEach)

const later = '2099-01-01T09:30:00Z', other = '2099-02-02T09:30:00Z', passed = '2026-10-01T09:30:00Z'
const state = useEditorState()
let editor: ReturnType<typeof usePostEditor>
let server: PostServer

beforeEach(() => {
  localStorage.clear()
  vi.useFakeTimers()
  useAuth().user.value = { id: 1, username: 'writer', role: 'user' }
  contributors.mockClear()
  updatePost.mockReset().mockImplementation((...request: Parameters<PostServer['update']>) => server.update(...request))
})
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals() })

async function open(space: string, fields: Record<string, unknown> = {}) {
  server = postServer(fields)
  getPost.mockReset().mockImplementation(server.get)
  const Page = { setup() { editor = usePostEditor(() => {}); return () => null } }
  const router = createRouter({ history: createWebHistory(), routes: [
    { path: '/', component: { render: () => null } }, { path: '/write/:space/:category/:slug', alias: '/editor/:space/:category/:slug', component: Page }, { path: '/s/:space/posts', component: { render: () => null } },
  ] })
  await router.push(noteRoute(space, 'ideas', 'due'))
  const wrapper = mount(RouterView, { global: { plugins: [router, createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  await flushPromises()
  return wrapper
}

/** Saves the way the space does: an article by its button, everything else by itself. */
async function save(space: string) {
  if (space === 'blog') press()
  await vi.advanceTimersByTimeAsync(5000)
}
/** The button that saves the text, which Retry and Ctrl+S are too. */
function press() {
  if (editor.postStatus.value === 'draft') editor.saveDraft()
  else editor.updatePublished()
}
async function type(title: string, space: string) {
  state.title.value = title
  await flushPromises()
  await save(space)
}
/** The server stores the next request, and the answer is lost. */
function loseAnswer() {
  updatePost.mockImplementationOnce(async (...request: Parameters<PostServer['update']>) => {
    await server.update(...request)
    throw new TypeError('Failed to fetch')
  })
}
/** The next request does not reach the server. */
const loseRequest = () => { updatePost.mockRejectedValueOnce(new TypeError('Failed to fetch')) }
/** Starts the automatic save of the title, which gets its answer when the returned function is called. */
async function holdSave(title: string) {
  let answer!: () => void
  updatePost.mockImplementationOnce(async (...request: Parameters<PostServer['update']>) => {
    await new Promise<void>(resolve => { answer = resolve })
    return server.update(...request)
  })
  state.title.value = title
  await flushPromises()
  await vi.advanceTimersByTimeAsync(500)
  return async () => { answer(); await flushPromises() }
}
const form = () => ({ draft: state.draft.value, publish_at: state.publishAt.value, visibility: state.visibility.value })
const onServer = () => ({ draft: server.post.draft, publish_at: server.post.publish_at ?? null, visibility: server.post.visibility })
const UNSAVED = 'Your changes are not saved yet.'
const IS_PUBLIC = 'This article has been published in the meantime.', PUBLISHED = `${IS_PUBLIC} ${UNSAVED}`
const CHANGED_ONLY = 'The post has changed in the meantime.'
const NOT_PUBLISHED = 'The post has changed in the meantime and was not published.'
const NOT_SCHEDULED = 'The post has changed in the meantime and was not scheduled.'
const NOT_RENAMED = 'The post has changed in the meantime and its slug was not renamed.'

describe.each(['blog', 'notes', 'wiki'])('a post in %s', space => {
  it.each([
    ['public', {}], ['private', { visibility: 'private' }], ['scheduled', { publish_at: later }], ['public since its time', { publish_at: passed }],
    ['a draft', { draft: true }], ['blocked', { publish_at: passed, schedule_blocked: true }], ['a blocked draft', { publish_at: passed, schedule_blocked: true, draft: true }],
    ['blocked and of another author', { publish_at: passed, schedule_blocked: true, limited_editing: true }],
  ])('that is %s keeps its state when only its text changed', async (_, fields) => {
    await open(space, fields)
    const before = { publish_at: null, ...server.post }
    for (const title of ['Edited', 'Edited again']) {
      await type(title, space)
      expect(server.post).toEqual({ ...before, title })
    }
    const { draft, visibility } = before, publish_at = before.publish_at ?? ''
    expect(updatePost.mock.calls.map(call => call[3])).toEqual(Array(2).fill(expect.objectContaining({
      draft, visibility, publish_at, expected_state: { draft, visibility, publish_at, schedule_blocked: before.schedule_blocked === true },
    })))
  })

  it('gets a changed visibility after a save that failed', async () => {
    await open(space)
    updatePost.mockRejectedValueOnce(new HttpError('Disk full', 500))
    state.visibility.value = 'private'
    await flushPromises()
    await save(space)
    expect(server.post.visibility).toBe('public')
    await type('Edited', space)
    expect(server.post).toMatchObject({ title: 'Edited', visibility: 'private' })
  })

  const changes: Array<[string, Record<string, unknown>, Partial<PostFull>, string]> = [
    ['published', { draft: true }, { draft: false }, PUBLISHED], ['made a draft', {}, { draft: true }, CHANGED],
    ['made private and scheduled', {}, { visibility: 'private', publish_at: later }, CHANGED], ['blocked', { publish_at: later }, { schedule_blocked: true }, CHANGED],
  ]
  it.each(changes)('that somebody else has %s keeps that when its text is saved', async (_, before, now, message) => {
    await open(space, before)
    Object.assign(server.post, now)
    const changed = onServer()
    await type('One', space)
    expect([form(), onServer(), editor.scheduleBlocked.value]).toEqual([changed, changed, server.post.schedule_blocked === true])
    if (space === 'blog' || editor.head.value.status === 'published') {
      expect([server.post.title, state.title.value, editor.saveState.value, editor.errors.value]).toEqual(['Due', 'One', 'error', [space === 'blog' ? message : CHANGED]])
      press()
      await flushPromises()
    }
    expect([server.post.title, onServer(), editor.saveState.value, editor.isDirty.value]).toEqual(['One', changed, 'saved', false])
    state.visibility.value = 'unlisted'
    await flushPromises()
    await save(space)
    expect([onServer(), editor.saveState.value]).toEqual([{ ...changed, visibility: 'unlisted' }, 'saved'])
  })

  it('that somebody else made private is saved at once, and stays private', async () => {
    await open(space)
    server.post.visibility = 'private'
    await type('One', space)
    expect(server.post).toMatchObject({ title: 'One', visibility: 'private' })
    expect([state.visibility.value, editor.saveState.value]).toEqual(['private', 'saved'])
  })

  it('that was published at its time while it was open is saved at once', async () => {
    const time = new Date(Date.now() + 60_000).toISOString()
    await open(space, { publish_at: time })
    await vi.advanceTimersByTimeAsync(60_000)
    server.post.publish_at = null
    await type('One', space)
    expect([server.post.title, onServer().publish_at, editor.saveState.value]).toEqual(['One', null, 'saved'])
  })

  it('keeps what the user changes while the save runs', async () => {
    await open(space)
    updatePost.mockImplementationOnce(async (...request: Parameters<PostServer['update']>) => {
      state.visibility.value = 'private'
      return server.update(...request)
    })
    await type('One', space)
    await type('Two', space)
    expect([state.visibility.value, server.post.visibility]).toEqual(['private', 'private'])
  })

  /** Leaves an unsaved copy of the post as `before`, and opens the post as it is `now`. */
  async function reopen(before: Record<string, unknown>, change: () => unknown, now: Record<string, unknown>) {
    const wrapper = await open(space, before)
    state.title.value = 'Edited'
    await change()
    await flushPromises()
    window.dispatchEvent(new Event('pagehide'))
    const copy = { ...localStorage }
    wrapper.unmount()
    await flushPromises()
    localStorage.clear()
    updatePost.mockClear()
    for (const [key, value] of Object.entries(copy)) localStorage.setItem(key, value)
    await open(space, now)
    editor.draftAutosave.restoreDraft()
    await flushPromises()
  }

  it.each<[Record<string, string>, Record<string, string>]>([
    [{}, { visibility: 'private' }], [{ visibility: 'private' }, {}], [{ publish_at: later }, { publish_at: other }], [{}, { publish_at: later }],
  ])('does not send what a local copy of %j has when the post is %j now', async (before, now) => {
    await reopen(before, () => {}, now)
    expect([state.title.value, state.visibility.value, state.publishAt.value]).toEqual(['Edited', now.visibility ?? 'public', now.publish_at ?? null])
    await save(space)
    expect(server.post).toMatchObject({ title: 'Edited', visibility: 'public', publish_at: null, ...now })
  })

  it('sends the visibility that was changed in a local copy', async () => {
    await reopen({}, () => { state.visibility.value = 'private' }, { body: 'Text of somebody else' })
    await save(space)
    expect(server.post).toMatchObject({ title: 'Edited', visibility: 'private' })
  })

  it('brings back a visibility that the user had taken back after a save without an answer', async () => {
    let before!: PostServer
    await reopen({ visibility: 'private' }, async () => {
      before = server
      loseAnswer()
      state.visibility.value = 'public'
      await flushPromises()
      await save(space)
      state.visibility.value = 'private'
    }, { visibility: 'public' })
    expect([before.post.visibility, state.visibility.value]).toEqual(['public', 'private'])
    await save(space)
    expect(server.post).toMatchObject({ title: 'Edited', visibility: 'private' })
  })

  it('takes neither visibility nor time from a copy that does not say what they were before', async () => {
    await reopen({}, () => {}, {})
    const key = Object.keys({ ...localStorage })[0]!
    const { base: _, ...copy } = JSON.parse(localStorage.getItem(key)!)
    localStorage.setItem(key, JSON.stringify({ ...copy, visibility: 'private', publishAt: later }))
    await open(space)
    editor.draftAutosave.restoreDraft()
    expect([state.title.value, state.visibility.value, state.publishAt.value]).toEqual(['Edited', 'public', null])
  })
})

describe.each(['blog', 'notes', 'wiki'])('a new address in %s', space => {
  const ctrlS = () => { window.dispatchEvent(new KeyboardEvent('keydown', { key: 's', ctrlKey: true })) }
  const ways: Array<[string, () => unknown]> = [
    ['the side bar', () => { vi.stubGlobal('prompt', () => 'due-soon'); return editor.handleRenameSlugFromRail() }],
    ['the settings', () => {
      state.slugEditing.value = true
      state.customSlug.value = 'due-soon'
      void editor.handleSlugRename('due-soon')
      state.slugEditing.value = false
    }],
  ]

  it.each(ways)('from %s that is refused is over: no later save sends it', async (_, rename) => {
    await open(space, { publish_at: later })
    server.post.publish_at = other
    await rename()
    await flushPromises()
    expect([server.post.slug, editor.saveState.value, editor.postChanged.value, editor.errors.value, editor.isDirty.value]).toEqual(['due', 'error', true, [NOT_RENAMED], false])
    await vi.advanceTimersByTimeAsync(5000)
    expect(updatePost).toHaveBeenCalledTimes(1)
    ctrlS()
    await flushPromises()
    expect([updatePost.mock.calls.length, server.post.slug, onServer().publish_at, editor.saveState.value, editor.errors.value]).toEqual([2, 'due', other, 'saved', []])
    await type('Edited', space)
    expect(server.post).toMatchObject({ title: 'Edited', slug: 'due' })
    await rename()
    await flushPromises()
    expect(server.post.slug).toBe('due-soon')
  })

  it.each(ways)('from %s that is taken does not stop the next save', async (_, rename) => {
    await open(space)
    updatePost.mockRejectedValueOnce(new HttpError('Slug already exists', 409))
    await rename()
    await flushPromises()
    expect(editor.errors.value).toEqual(['Slug already exists'])
    press()
    await flushPromises()
    expect([server.post.slug, updatePost.mock.calls.at(-1)![3].slug, editor.saveState.value, editor.errors.value]).toEqual(['due', undefined, 'saved', []])
  })

  it.each(['before', 'after'])('is refused %s the next keystroke without losing the edit', async order => {
    await open(space)
    // Let the notes and wiki load timer expire before the title changes.
    await vi.advanceTimersByTimeAsync(500)
    expect(updatePost).not.toHaveBeenCalled()
    const taken = 'Slug already exists'
    let refuse!: () => void
    updatePost.mockImplementationOnce(() => new Promise<never>((_, reject) => {
      refuse = () => reject(new HttpError(taken, 409))
    }))

    const renaming = editor.handleSlugRename('due-soon')
    await flushPromises()
    expect(updatePost).toHaveBeenCalledWith(space, 'ideas', 'due',
      expect.objectContaining({ title: 'Due', body: 'Text', slug: 'due-soon' }))

    const typeKey = async () => { state.title.value += '!'; await flushPromises() }
    if (order === 'after') {
      await typeKey()
      // The first timer fires while the rename is still pending.
      if (space !== 'blog') await vi.advanceTimersByTimeAsync(500)
    }
    expect(updatePost).toHaveBeenCalledTimes(1)
    expect([editor.saveState.value, editor.errors.value, editor.isDirty.value]).toEqual(['saving', [], order === 'after'])
    refuse()
    await renaming
    await flushPromises()
    expect([editor.saveState.value, editor.errors.value, editor.postChanged.value, editor.isDirty.value])
      .toEqual(['error', [taken], false, order === 'after'])

    if (order === 'before') await typeKey()
    expect(updatePost).toHaveBeenCalledTimes(1)
    expect([server.post.title, state.title.value, editor.isDirty.value, editor.errors.value])
      .toEqual(['Due', 'Due!', true, [taken]])

    if (space === 'blog') await save(space)
    else {
      await vi.advanceTimersByTimeAsync(499)
      expect(updatePost).toHaveBeenCalledTimes(1)
      await vi.advanceTimersByTimeAsync(1)
    }
    expect(updatePost).toHaveBeenCalledTimes(2)
    expect(updatePost).toHaveBeenLastCalledWith(space, 'ideas', 'due',
      expect.objectContaining({ title: 'Due!', body: 'Text' }))
    expect(updatePost.mock.calls.at(-1)![3].slug).toBeUndefined()
    expect(server.post).toMatchObject({ title: 'Due!', slug: 'due' })
    expect([editor.saveState.value, editor.isDirty.value, editor.errors.value])
      .toEqual(['saved', false, space === 'blog' ? [] : [taken]])
  })

  it('is no change of the post while it is only typed', async () => {
    await open(space, { publish_at: later })
    state.slugEditing.value = true
    state.customSlug.value = 'due-soon'
    await flushPromises()
    await vi.advanceTimersByTimeAsync(5000)
    expect(updatePost).not.toHaveBeenCalled()
    expect([editor.isDirty.value, editor.saveState.value]).toEqual([false, 'saved'])
    const leave = new Event('beforeunload', { cancelable: true })
    window.dispatchEvent(leave)
    window.dispatchEvent(new Event('pagehide'))
    expect([leave.defaultPrevented, { ...localStorage }]).toEqual([false, {}])

    server.post.publish_at = other
    void editor.handleSlugRename('due-soon')
    await flushPromises()
    expect(editor.errors.value).toEqual([NOT_RENAMED])
  })

  it('that is typed while the text is saved does not count as unsaved, also after it is cancelled', async () => {
    await open(space)
    state.slugEditing.value = true
    state.customSlug.value = 'due-so'
    await type('Edited', space)
    expect(editor.saveState.value).toBe('saved')
    state.slugEditing.value = false
    state.customSlug.value = ''
    await flushPromises()
    expect(editor.saveState.value).toBe('saved')
  })

  it.each(['', 'due-so'])('that is typed as "%s" changes neither the save of the text nor the post that the page shows', async typed => {
    await open(space)
    state.slugEditing.value = true
    state.customSlug.value = typed
    await type('Edited', space)
    expect([server.post.title, editor.missingReason.value, editor.saveState.value]).toEqual(['Edited', null, 'saved'])
    expect(contributors.mock.calls.filter(call => call[2] !== 'due')).toEqual([])
    expect(contributors.mock.calls.length > 0).toBe(space === 'wiki')
  })

  it('is not saved while it is only typed', async () => {
    await open(space)
    state.slugEditing.value = true
    state.customSlug.value = 'due-so'
    await type('Edited', space)
    expect([server.post.title, server.post.slug, state.customSlug.value]).toEqual(['Edited', 'due', 'due-so'])
  })
})

describe.each(['notes', 'wiki'])('a page in %s that saves itself', space => {
  /** Its time passes while it is open. The account that set the time lost access, so the scheduler makes it a draft. */
  async function openAndBlock() {
    await open(space, { publish_at: later })
    Object.assign(server.post, { draft: true, publish_at: later, schedule_blocked: true })
    await type('One', space)
    expect([server.post.title, editor.publishTime.value?.state]).toEqual(['One', 'scheduleBlocked'])
  }

  it('keeps the time and the block that it did not know', async () => {
    await openAndBlock()
    await type('Two', space)
    expect(server.post).toMatchObject({ title: 'Two', draft: true, publish_at: later, schedule_blocked: true })
  })

  it('is not published by itself when an administrator has scheduled it again', async () => {
    await openAndBlock()
    Object.assign(server.post, { draft: false, publish_at: other, schedule_blocked: undefined })
    await type('Two', space)
    expect(server.post).toMatchObject({ title: 'One', draft: false, publish_at: other })
  })

  it.each([
    ['Save', () => press()], ['Save after a failed save', async () => { loseRequest(); press(); await flushPromises(); press() }], ['a new address', () => editor.handleSlugRename('due-soon')],
    ['an address from the side bar', () => { vi.stubGlobal('prompt', () => 'due-soon'); void editor.handleRenameSlugFromRail() }],
  ])('keeps the time of a draft with %s', async (_, act) => {
    await open(space, { draft: true, publish_at: later })
    state.title.value = 'One'
    await flushPromises()
    await act()
    await flushPromises()
    expect(server.post).toMatchObject({ title: 'One', draft: true, publish_at: later })
  })

  it('keeps the time of a draft', async () => {
    await open(space, { draft: true, publish_at: later })
    await type('One', space)
    expect(server.post).toMatchObject({ title: 'One', draft: true, publish_at: later })
  })

  it('fails when the post changes again before the second request, and then saves by itself', async () => {
    await open(space)
    server.post.visibility = 'unlisted'
    updatePost.mockImplementationOnce(server.update).mockImplementationOnce(async (...request: Parameters<PostServer['update']>) => {
      server.post.visibility = 'private'
      return server.update(...request)
    })
    state.title.value = 'One'
    await flushPromises()
    await vi.advanceTimersByTimeAsync(500)
    expect([updatePost.mock.calls.length, server.post.title, editor.saveState.value, editor.errors.value]).toEqual([2, 'Due', 'error', [CHANGED]])
    await vi.advanceTimersByTimeAsync(5000)
    expect(server.post).toMatchObject({ title: 'One', visibility: 'private' })
  })

  it.each([
    ['requestPublish', () => editor.requestPublish(), NOT_PUBLISHED], ['scheduleFor', () => { editor.scheduleTime.value = '2099-05-05T10:00'; editor.confirmSchedule() }, NOT_SCHEDULED],
  ])('sends nothing after %s when the text was refused before it', async (_, act, message) => {
    await open(space, { publish_at: later })
    server.post.draft = true
    state.title.value = 'One'
    await flushPromises()
    act()
    await flushPromises()
    expect([updatePost.mock.calls.length, server.post.title, server.post.draft, server.post.publish_at]).toEqual([1, 'Due', true, later])
    expect([editor.saveState.value, editor.errors.value]).toEqual(['error', [`${message} Your changes are not saved yet.`]])
    await vi.advanceTimersByTimeAsync(5000)
    expect([server.post.title, server.post.draft, editor.saveState.value, editor.errors.value]).toEqual(['One', true, 'saved', [message]])
    editor.updatePublished()
    await flushPromises()
    expect(editor.errors.value).toEqual([])
  })

  it('keeps the reason of a refused Publish now, and saves nothing by itself when nothing was typed', async () => {
    await open(space, { publish_at: later })
    server.post.publish_at = other
    editor.requestPublish()
    await flushPromises()
    await vi.advanceTimersByTimeAsync(5000)
    expect([updatePost.mock.calls.length, onServer().publish_at, state.publishAt.value, editor.isDirty.value]).toEqual([1, other, other, false])
    expect(editor.errors.value).toEqual([NOT_PUBLISHED])
    editor.requestPublish()
    await flushPromises()
    expect([onServer(), editor.saveState.value, editor.errors.value]).toEqual([{ draft: false, publish_at: null, visibility: 'public' }, 'saved', []])
  })

  it('keeps the reason of a refused Publish now while the automatic save fails and then works', async () => {
    await open(space, { publish_at: later })
    updatePost.mockRejectedValueOnce(new HttpError('Post author access required', 403)).mockRejectedValueOnce(new HttpError('Disk full', 500))
    editor.requestPublish()
    await flushPromises()
    await type('One', space)
    expect([editor.saveState.value, editor.errors.value]).toEqual(['error', ['Post author access required', 'Disk full']])
    await type('Two', space)
    expect([server.post.title, editor.saveState.value, editor.errors.value]).toEqual(['Two', 'saved', ['Post author access required']])
  })

  it('still says that the post changed once the automatic save has stored the text of a refused Save', async () => {
    await open(space, { publish_at: later })
    server.post.publish_at = other
    state.title.value = 'One'
    await flushPromises()
    press()
    await flushPromises()
    expect([server.post.title, editor.errors.value]).toEqual(['Due', [`${CHANGED_ONLY} ${UNSAVED}`]])
    await vi.advanceTimersByTimeAsync(5000)
    expect([server.post.title, editor.saveState.value, editor.errors.value]).toEqual(['One', 'saved', [CHANGED_ONLY]])
  })

  it.each([
    ['Publish now', () => editor.requestPublish(), CHANGED_ONLY], ['Schedule', () => { editor.scheduleTime.value = '2099-05-05T10:00'; editor.confirmSchedule() }, NOT_SCHEDULED],
    ['a new slug', () => editor.handleSlugRename('due-soon'), NOT_RENAMED],
  ])('is not called an article when it is public now and %s was refused', async (_, act, message) => {
    await open(space, { publish_at: later, visibility: 'private' })
    Object.assign(server.post, { publish_at: null, visibility: 'public' })
    await act()
    await flushPromises()
    expect([updatePost.mock.calls.length, editor.errors.value]).toEqual([1, [message]])
  })

  it.each<[string, () => unknown, boolean, string[]]>([
    ['Publish now that was stored', () => editor.requestPublish(), true, []],
    ['Schedule that was stored', () => { editor.scheduleTime.value = localTimeValue(other); editor.confirmSchedule() }, true, []],
    ['Publish now that did not arrive', () => editor.requestPublish(), false, ['Failed to fetch']],
  ])('knows by the next automatic save whether to keep the error of a %s', async (_, act, arrives, errors) => {
    await open(space, { publish_at: later })
    if (arrives) loseAnswer()
    else { loseRequest(); server.post.visibility = 'private' }
    act()
    await flushPromises()
    expect(editor.errors.value).toEqual(['Failed to fetch'])
    await type('One', space)
    expect([server.post.title, editor.saveState.value, editor.errors.value]).toEqual(['One', 'saved', errors])
  })

  it('drops the reason of a failed Save once the automatic save has stored the text', async () => {
    await open(space)
    updatePost.mockRejectedValueOnce(new HttpError('Disk full', 500))
    state.title.value = 'One'
    await flushPromises()
    press()
    await flushPromises()
    expect(editor.errors.value).toEqual(['Disk full'])
    await vi.advanceTimersByTimeAsync(5000)
    expect([server.post.title, editor.saveState.value, editor.errors.value]).toEqual(['One', 'saved', []])
  })
})

describe.each(['notes', 'wiki'])('a page in %s, which saves by itself,', space => {
  const opened: Array<[string, Record<string, unknown>, Partial<PostFull>]> = [
    ['published its draft', { draft: true }, { draft: false }],
    ['published it before its time', { publish_at: later }, { publish_at: undefined }],
    ['published it although its time was blocked', { publish_at: later, schedule_blocked: true }, { publish_at: undefined, schedule_blocked: undefined }],
    ['made it public', { visibility: 'private' }, { visibility: 'public' }],
    ['made it readable with its link', { visibility: 'private' }, { visibility: 'unlisted' }],
    ['made it public while its time was blocked', { publish_at: later, schedule_blocked: true, visibility: 'private' }, { visibility: 'public' }],
    ['made its blocked draft public', { draft: true, publish_at: later, schedule_blocked: true, visibility: 'private' }, { visibility: 'public' }],
    ['given it an earlier time', { publish_at: other }, { publish_at: later }],
    ['made it public from its time', { publish_at: later, visibility: 'private' }, { visibility: 'public' }],
    ['scheduled its draft', { draft: true }, { draft: false, publish_at: later }],
    ['given it a new time after a block', { publish_at: later, schedule_blocked: true }, { publish_at: other, schedule_blocked: undefined }],
  ]
  describe.each<[string, () => Promise<unknown>]>([
    ['the automatic save', () => vi.advanceTimersByTimeAsync(5000)], ['Ctrl+S', async () => { press(); await vi.advanceTimersByTimeAsync(5000) }],
  ])('refused at %s', (_, first) => {
    it.each(opened)('waits for a press once somebody has %s', async (_, before, now) => {
      await open(space, before)
      Object.assign(server.post, now)
      const changed = onServer()
      state.title.value = 'One'
      await flushPromises()
      await first()
      await type('Two', space)
      expect([server.post.title, state.title.value, editor.isDirty.value]).toEqual(['Due', 'Two', true])
      expect([form(), editor.saveState.value, editor.postChanged.value, editor.errors.value]).toEqual([changed, 'error', true, [CHANGED]])
      press()
      await flushPromises()
      expect([server.post.title, onServer(), editor.saveState.value, editor.errors.value]).toEqual(['Two', changed, 'saved', []])
      await type('Three', space)
      expect([server.post.title, onServer()]).toEqual(['Three', changed])
    })
  })

  it('still waits when the press did not reach the server', async () => {
    await open(space, { draft: true })
    server.post.draft = false
    await type('One', space)
    loseRequest()
    press()
    await flushPromises()
    await type('Two', space)
    expect([server.post.title, editor.saveState.value, editor.postChanged.value]).toEqual(['Due', 'error', false])
    press()
    await flushPromises()
    expect([server.post.title, editor.saveState.value]).toEqual(['Two', 'saved'])
  })

  it('sends by itself what the user made public, also when the answer to that was lost', async () => {
    await open(space, { visibility: 'private' })
    loseAnswer()
    state.visibility.value = 'public'
    await flushPromises()
    await save(space)
    await type('One', space)
    expect([server.post.title, server.post.visibility, editor.saveState.value]).toEqual(['One', 'public', 'saved'])
  })

  it.each([['the automatic save', () => {}], ['Ctrl+S', press]])('does not make a page public after %s that somebody published as private while the user chose public for the draft', async (_, act) => {
    await open(space, { draft: true, visibility: 'private' })
    server.post.draft = false
    state.visibility.value = 'public'
    await flushPromises()
    act()
    await flushPromises()
    await save(space)
    expect([onServer(), editor.saveState.value]).toEqual([{ draft: false, publish_at: null, visibility: 'private' }, 'error'])
    press()
    await flushPromises()
    expect([onServer().visibility, editor.saveState.value]).toEqual(['public', 'saved'])
  })

  it('waits for a press although the title was empty when the save was refused', async () => {
    await open(space, { draft: true })
    const answer = await holdSave('One')
    server.post.draft = false
    state.title.value = ''
    await answer()
    expect([updatePost.mock.calls.length, editor.errors.value]).toEqual([1, [CHANGED]])
    await type('Two', space)
    expect([updatePost.mock.calls.length, server.post.title, editor.errors.value]).toEqual([1, 'Due', [CHANGED]])
  })

  const schedule = () => { editor.scheduleTime.value = '2099-05-05T10:00'; editor.confirmSchedule() }
  it.each<[string, Record<string, unknown>, Partial<PostFull>, () => unknown, string, string]>([
    ['a new slug', { draft: true }, { draft: false }, () => editor.handleSlugRename('due-soon'), 'Due', `${NOT_RENAMED} ${UNSAVED}`],
    ['Publish now', { publish_at: later, visibility: 'private' }, { publish_at: undefined, visibility: 'public' }, () => editor.requestPublish(), 'Due', CHANGED],
    ['Publish now on a page that is still scheduled', { publish_at: later, visibility: 'private' }, { visibility: 'public' }, () => editor.requestPublish(), 'Due', `${NOT_PUBLISHED} ${UNSAVED}`],
    ['Schedule', { publish_at: later, visibility: 'private' }, { visibility: 'public' }, schedule, 'Due', `${NOT_SCHEDULED} ${UNSAVED}`],
  ])('does not do %s that was pressed during the save which found more readers', async (_, before, now, act, title, message) => {
    await open(space, before)
    const answer = await holdSave('One')
    Object.assign(server.post, now)
    const changed = onServer()
    void act()
    await answer()
    expect([server.post.title, server.post.slug, onServer(), editor.errors.value]).toEqual([title, 'due', changed, [message]])
  })

  it.each<[string, Partial<PostFull>]>([['made it a draft', { draft: true, publish_at: undefined }], ['set another time', { publish_at: other }]])('keeps the page as it is when somebody has %s before a press during the save', async (_, now) => {
    for (const [act, message] of [[() => editor.requestPublish(), NOT_PUBLISHED], [schedule, NOT_SCHEDULED]] as const) {
      const wrapper = await open(space, { publish_at: later })
      const answer = await holdSave('One')
      Object.assign(server.post, now)
      const changed = onServer()
      act()
      await answer()
      expect([server.post.title, onServer(), editor.errors.value]).toEqual(['One', changed, [message]])
      wrapper.unmount()
    }
  })

  it('does not send the text when a schedule dialog that was open during the refusal is confirmed', async () => {
    await open(space, { publish_at: later })
    editor.scheduleTime.value = '2099-05-05T10:00'
    delete server.post.publish_at
    await type('One', space)
    expect([server.post.title, editor.errors.value]).toEqual(['Due', [CHANGED]])
    const requests = updatePost.mock.calls.length
    editor.confirmSchedule()
    await flushPromises()
    expect([updatePost.mock.calls.length, server.post.title, editor.errors.value]).toEqual([requests, 'Due', [`${NOT_SCHEDULED} ${UNSAVED}`]])
    press()
    await flushPromises()
    schedule()
    await flushPromises()
    expect([server.post.title, onServer().publish_at !== null, editor.errors.value]).toEqual(['One', true, []])
  })

  it('keeps saying that the page has changed next to another error', async () => {
    await open(space, { draft: true })
    server.post.draft = false
    await type('One', space)
    editor.error.value = 'Could not upload the file.'
    await type('Two', space)
    expect(editor.errors.value).toEqual(['Could not upload the file.', CHANGED])
  })

  it.each([['a new slug', () => editor.handleSlugRename('due-soon'), NOT_RENAMED], ['Schedule', schedule, NOT_SCHEDULED]])('says that text is not saved which was typed after %s was refused', async (_, act, message) => {
    await open(space, { publish_at: later })
    delete server.post.publish_at
    await act()
    await flushPromises()
    expect(editor.errors.value).toEqual([message])
    await type('One', space)
    expect([server.post.title, editor.errors.value]).toEqual(['Due', [message, UNSAVED]])
    for (const shown of [message, UNSAVED]) editor.dismissError(shown)
    await type('Two', space)
    expect([server.post.title, editor.errors.value]).toEqual(['Due', [CHANGED]])
    press()
    await flushPromises()
    expect([server.post.title, editor.errors.value]).toEqual(['Two', []])
  })

  it('forgets what a Publish now without an answer asked for once a later save is stored', async () => {
    await open(space, { publish_at: later })
    loseRequest()
    editor.requestPublish()
    await flushPromises()
    await type('One', space)
    delete server.post.publish_at
    await type('Two', space)
    expect([server.post.title, editor.errors.value.at(-1)]).toEqual(['One', CHANGED])
  })
})

it.each([['blog', 'This article has been published in the meantime and its slug was not renamed.'], ['notes', NOT_RENAMED], ['wiki', NOT_RENAMED]])('gives a page in %s that was published meanwhile a new slug only once its text is saved', async (space, message) => {
  await open(space, { draft: true })
  server.post.draft = false
  state.title.value = 'One'
  await flushPromises()
  for (let time = 0; time < 2; time++) {
    await editor.handleSlugRename('due-soon')
    await flushPromises()
    await vi.advanceTimersByTimeAsync(5000)
    expect([server.post.title, server.post.slug, editor.errors.value]).toEqual(['Due', 'due', [`${message} ${UNSAVED}`]])
  }
  press()
  await flushPromises()
  await editor.handleSlugRename('due-soon')
  await flushPromises()
  expect([server.post.title, server.post.slug, editor.errors.value]).toEqual(['One', 'due-soon', []])
})

it('takes a page that somebody else scheduled for the same time as scheduled', async () => {
  await open('wiki', { publish_at: later })
  server.post.publish_at = '2099-05-05T10:00:00Z'
  editor.scheduleTime.value = localTimeValue('2099-05-05T10:00:00Z')
  editor.confirmSchedule()
  await flushPromises()
  expect([server.post.publish_at, editor.saveState.value, editor.error.value]).toEqual(['2099-05-05T10:00:00Z', 'saved', ''])
})

/** Without a time in the request, the server publishes a draft at once. */
it.each([['requestSchedule', later], ['requestPublish', null]] as const)('sends draft state and time after %s', async (action, time) => {
  await open('blog', { draft: true, publish_at: later })
  editor[action]()
  editor.confirmPublish()
  await flushPromises()
  expect(onServer()).toEqual({ draft: false, publish_at: time, visibility: 'public' })
})

it('gives a scheduled article a new time, which it keeps when its text is saved', async () => {
  await open('blog', { publish_at: later })
  state.publishAt.value = other
  await flushPromises()
  await save('blog')
  await type('Edited', 'blog')
  expect([server.post.title, onServer(), updatePost.mock.calls.length]).toEqual(['Edited', { draft: false, publish_at: other, visibility: 'public' }, 2])
})

it.each([['without a time', null], ['with a time, which goes', later]])('makes an article %s a draft', async (_, publish_at) => {
  await open('blog', { publish_at })
  editor.saveDraft()
  await flushPromises()
  expect(onServer()).toEqual({ draft: true, publish_at: null, visibility: 'public' })
})

describe.each([['a private draft', { draft: true, visibility: 'private' }], ['a private article with a time', { publish_at: later, visibility: 'private' }]])('%s that somebody else made public', (_, before) => {
  it.each([
    ['Publish', () => { editor.requestPublish(); editor.confirmPublish() }, IS_PUBLIC],
    ['Schedule', () => { editor.requestSchedule(); editor.confirmPublish() }, 'This article has been published in the meantime and was not scheduled.'],
    ['a new slug', () => editor.handleSlugRename('due-soon'), 'This article has been published in the meantime and its slug was not renamed.'],
  ])('says so after %s, and what of the form is not saved', async (_, act, message) => {
    for (const title of ['Due', 'One']) {
      await open('blog', before)
      updatePost.mockClear()
      state.title.value = title
      await flushPromises()
      Object.assign(server.post, { draft: false, publish_at: null, visibility: 'public' })
      await act()
      await flushPromises()
      expect([updatePost.mock.calls.length, server.post.title, server.post.slug, editor.errors.value]).toEqual([1, 'Due', 'due', [title === 'One' ? `${message} ${UNSAVED}` : message]])
    }
  })
})

it('says that the text may not be saved when an earlier save got no answer', async () => {
  await open('blog')
  loseRequest()
  press()
  await flushPromises()
  server.post.draft = true
  press()
  await flushPromises()
  expect(editor.errors.value).toEqual([CHANGED])
})

it('shows an article as a draft again when its first publication failed, and stores its text', async () => {
  await open('blog', { draft: true })
  editor.requestPublish()
  editor.confirmPublish()
  await flushPromises()
  expect([editor.postStatus.value, onServer().draft]).toEqual(['published', false])
  getPost.mockRejectedValue(new HttpError('Post not found', 404))
  updatePost.mockImplementationOnce(async (...request: Parameters<PostServer['update']>) => {
    const answer = await server.update(...request)
    server.post.draft = true
    return { ...answer, draft: true }
  })
  await type('Edited', 'blog')
  expect([server.post.title, editor.postStatus.value, editor.saveState.value, editor.isDirty.value, editor.error.value]).toEqual(['Edited', 'draft', 'saved', false, ''])
  await type('Edited again', 'blog')
  expect([server.post.title, onServer().draft]).toEqual(['Edited again', true])
  editor.requestPublish()
  editor.confirmPublish()
  await flushPromises()
  expect([editor.postStatus.value, onServer().draft]).toEqual(['published', false])
})

it('does not publish an article with another visibility than the dialog showed', async () => {
  await open('blog', { draft: true, visibility: 'private' })
  editor.requestPublish()
  server.post.visibility = 'public'
  editor.confirmPublish()
  await flushPromises()
  expect(onServer()).toEqual({ draft: true, publish_at: null, visibility: 'public' })
  expect([state.visibility.value, editor.error.value]).toEqual(['public', NOT_PUBLISHED])
})

it('does not schedule an article again with another visibility than the dialog showed', async () => {
  await open('blog', { publish_at: later, visibility: 'private' })
  editor.requestSchedule()
  server.post.visibility = 'public'
  editor.confirmPublish()
  await flushPromises()
  expect([updatePost.mock.calls.length, state.visibility.value, editor.error.value, editor.isDirty.value]).toEqual([1, 'public', NOT_SCHEDULED, false])
})

it.each(['notes', 'wiki'])('does not publish a page in %s with another visibility than it showed', async space => {
  await open(space, { publish_at: later, visibility: 'private' })
  state.title.value = 'One'
  await flushPromises()
  server.post.visibility = 'public'
  editor.requestPublish()
  await flushPromises()
  expect([updatePost.mock.calls.length, server.post.title, onServer()]).toEqual([1, 'Due', { draft: false, publish_at: later, visibility: 'public' }])
  expect([state.visibility.value, editor.error.value]).toEqual(['public', `${NOT_PUBLISHED} Your changes are not saved yet.`])
})

it('does not put the text of a blocked article on the page that somebody else published after its time', async () => {
  const time = new Date(Date.now() + 60_000).toISOString()
  await open('blog', { publish_at: time, schedule_blocked: true })
  Object.assign(server.post, { publish_at: null, schedule_blocked: undefined })
  await type('One', 'blog')
  expect([updatePost.mock.calls.length, server.post.title, editor.saveState.value]).toEqual([1, 'Due', 'error'])
  await save('blog')
  expect(server.post).toMatchObject({ title: 'One', draft: false, publish_at: null })
})

it.each([['scheduled', { publish_at: later }], ['blocked', { publish_at: later, schedule_blocked: true }], ['private', { visibility: 'private' }]])('says that an article that was %s has been published', async (_, fields) => {
  await open('blog', fields)
  Object.assign(server.post, { publish_at: null, schedule_blocked: undefined, visibility: 'public' })
  await type('One', 'blog')
  expect([server.post.title, editor.error.value]).toEqual(['Due', PUBLISHED])
})

it.each([['public', {}], ['scheduled', { publish_at: later }]])('does not send the text of a private article that is %s to more people than the editor knew', async (_, fields) => {
  await open('blog', { visibility: 'private', ...fields })
  server.post.visibility = 'public'
  await type('One', 'blog')
  expect([updatePost.mock.calls.length, server.post.title, state.visibility.value, editor.saveState.value]).toEqual([1, 'Due', 'public', 'error'])
  await save('blog')
  expect(server.post).toMatchObject({ title: 'One', visibility: 'public' })
})

it('sends the visibility that the user chose for a private article that somebody else made public', async () => {
  await open('blog', { visibility: 'private' })
  server.post.visibility = 'public'
  state.visibility.value = 'unlisted'
  await type('One', 'blog')
  expect([server.post.title, server.post.visibility, editor.saveState.value]).toEqual(['One', 'unlisted', 'saved'])
})

it('sends a visibility that the user took back after a save without an answer', async () => {
  await open('blog', { visibility: 'private' })
  loseAnswer()
  state.visibility.value = 'public'
  await type('One', 'blog')
  state.visibility.value = 'private'
  await type('Two', 'blog')
  expect([server.post.title, server.post.visibility, editor.saveState.value]).toEqual(['Two', 'private', 'saved'])
})

/** The scheduler makes a blocked article a draft when its time passes. */
it.each([
  ['Update', press], ['Schedule', () => { editor.requestSchedule(); editor.confirmPublish() }],
  ['Update, the first of which did not arrive,', async () => { loseRequest(); press(); await flushPromises(); server.post.draft = true; press() }],
])('keeps the new time of an article that the server made a draft, for a second press of %s', async (_, act) => {
  await open('blog', { publish_at: passed, schedule_blocked: true })
  if (act !== press) server.post.draft = false
  state.publishAt.value = later
  await flushPromises()
  server.post.draft = true
  await act()
  await flushPromises()
  expect(server.post).toMatchObject({ draft: true, publish_at: passed, schedule_blocked: true })
  expect([editor.saveState.value, state.publishAt.value]).toEqual(['error', later])
  press()
  await flushPromises()
  expect(onServer()).toEqual({ draft: false, publish_at: later, visibility: 'public' })
  expect([editor.saveState.value, editor.postStatus.value]).toEqual(['saved', 'scheduled'])
})

describe.each(['blog', 'notes', 'wiki'])('a save in %s that got no answer', space => {
  it('is followed by one that takes the first back', async () => {
    await open(space, { visibility: 'private' })
    loseAnswer()
    state.visibility.value = 'public'
    await flushPromises()
    await save(space)
    expect([server.post.visibility, editor.saveState.value]).toEqual(['public', 'error'])
    state.visibility.value = 'private'
    await flushPromises()
    expect(editor.isDirty.value).toBe(true)
    await save(space)
    expect([server.post.visibility, editor.saveState.value, editor.isDirty.value]).toEqual(['private', 'saved', false])
  })

  it('is followed by one that takes the first back after a second that did not arrive', async () => {
    await open(space, { visibility: 'private' })
    loseAnswer()
    state.visibility.value = 'public'
    await flushPromises()
    await save(space)
    loseRequest()
    state.visibility.value = 'private'
    await flushPromises()
    await save(space)
    await type('Edited', space)
    expect(server.post).toMatchObject({ title: 'Edited', visibility: 'private' })
  })

  it('is sent again when the server did not store it', async () => {
    await open(space, { visibility: 'private' })
    loseRequest()
    state.visibility.value = 'public'
    await flushPromises()
    await save(space)
    await type('Edited', space)
    expect(server.post).toMatchObject({ title: 'Edited', visibility: 'public' })
  })

  it('changes nothing while the post cannot be read, and still knows what the user changed', async () => {
    await open(space, { visibility: 'private' })
    loseAnswer()
    state.visibility.value = 'public'
    await flushPromises()
    await save(space)
    getPost.mockRejectedValueOnce(new TypeError('Failed to fetch'))
    state.visibility.value = 'private'
    await flushPromises()
    await save(space)
    expect([server.post.visibility, editor.saveState.value, editor.errors.value]).toEqual(['public', 'error', ['Failed to fetch']])
    press()
    await flushPromises()
    expect(server.post.visibility).toBe('private')
  })

  it.each([400, 403, 409])('reads nothing again after a refusal with %s', async status => {
    await open(space)
    updatePost.mockRejectedValueOnce(new HttpError('Refused', status))
    await type('One', space)
    await type('Two', space)
    expect([getPost.mock.calls.length, server.post.title]).toEqual([1, 'Two'])
  })

  it.each([['scheduled', { publish_at: later }], ['blocked', { publish_at: passed, schedule_blocked: true }]])('leaves a post that was %s published when Publish now is pressed again', async (_, fields) => {
    await open(space, fields)
    for (const press of [1, 2]) {
      if (press === 1) loseAnswer()
      editor.requestPublish()
      if (space === 'blog') editor.confirmPublish()
      await flushPromises()
      expect([press, onServer(), editor.saveState.value]).toEqual([press, { draft: false, publish_at: null, visibility: 'public' }, press === 1 ? 'error' : 'saved'])
    }
    expect([form(), editor.publishTime.value, editor.scheduleBlocked.value]).toEqual([onServer(), null, false])
  })

  it('leaves it published when its text is saved after Publish now', async () => {
    await open(space, { publish_at: later })
    loseAnswer()
    editor.requestPublish()
    if (space === 'blog') editor.confirmPublish()
    await flushPromises()
    await type('Edited', space)
    if (space === 'blog') await save(space)
    expect(server.post).toMatchObject({ title: 'Edited', draft: false, publish_at: null })
  })
})

describe('an administrator who scheduled the page of another author and got no answer', () => {
  async function scheduleWithoutAnswer() {
    await open('wiki', { publish_at: passed, schedule_blocked: true, limited_editing: true })
    loseAnswer()
    editor.scheduleTime.value = '2099-05-05T10:00'
    editor.confirmSchedule()
    await flushPromises()
    expect([editor.saveState.value, server.post.publish_at]).toEqual(['error', new Date('2099-05-05T10:00').toISOString()])
    const hidden = new HttpError('Post not found', 404)
    getPost.mockRejectedValue(hidden)
    updatePost.mockReset().mockRejectedValue(hidden)
  }

  it.each([['Retry', () => press()], ['Schedule', () => { editor.scheduleTime.value = '2099-05-05T10:00'; editor.confirmSchedule() }]])('goes back to the list with %s', async (_, act) => {
    await scheduleWithoutAnswer()
    act()
    await flushPromises()
    expect([window.location.pathname, history.state.saved, updatePost.mock.calls.length]).toEqual(['/s/wiki/posts', undefined, 1])
  })

  it('keeps the text in this browser, because the server may not have it', async () => {
    await open('wiki', { publish_at: passed, schedule_blocked: true, limited_editing: true })
    loseRequest()
    state.title.value = 'Edited'
    state.publishAt.value = later
    await flushPromises()
    press()
    await flushPromises()
    updatePost.mockReset().mockRejectedValue(new HttpError('Post not found', 404))
    press()
    await flushPromises()
    expect([window.location.pathname, server.post.title]).toEqual(['/s/wiki/posts', 'Due'])
    expect(Object.values({ ...localStorage }).join()).toContain('Edited')
  })

  it('keeps text that was typed since', async () => {
    await scheduleWithoutAnswer()
    await type('Edited', 'wiki')
    expect([editor.errors.value.at(-1), state.title.value, editor.isDirty.value]).toEqual(['Post not found', 'Edited', true])
    expect(window.location.pathname).toContain('/write/wiki')
  })
})

it('does not publish again what an administrator published, but saves the text with the next press', async () => {
  await open('blog', { draft: true })
  loseAnswer()
  editor.requestPublish()
  editor.confirmPublish()
  await flushPromises()
  state.title.value = 'Edited'
  editor.saveDraft()
  await flushPromises()
  expect([server.post.title, server.post.draft, editor.postStatus.value, editor.error.value]).toEqual(['Due', false, 'published', PUBLISHED])
  editor.updatePublished()
  await flushPromises()
  expect(server.post).toMatchObject({ title: 'Edited', draft: false })
})

it.each(['blog', 'notes', 'wiki'])('keeps a changed visibility in %s that is refused while the post is being published', async space => {
  const busy = 'This post is being published. Try again in a moment.'
  await open(space)
  updatePost.mockRejectedValueOnce(new HttpError(busy, 409))
  state.visibility.value = 'private'
  await type('One', space)
  const shown = () => [state.title.value, state.visibility.value, editor.saveState.value, editor.postChanged.value, editor.isDirty.value]
  expect([server.post.title, ...shown(), editor.errors.value]).toEqual(['Due', 'One', 'private', 'error', false, true, [busy]])
  press()
  await flushPromises()
  expect([server.post.title, server.post.visibility, editor.saveState.value, editor.errors.value]).toEqual(['One', 'private', 'saved', []])
})
