/** Visibility, draft state and publication time go to the server only when this editor changed them. */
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
import { postServer, type PostServer } from '@/utils/post-server-test-fixtures'
import { usePostEditor } from './usePostEditor'

const { getPost, updatePost, createPost } = vi.hoisted(() => ({ getPost: vi.fn(), updatePost: vi.fn(), createPost: vi.fn() }))
vi.mock('@/api/client', async importOriginal => ({
  ...await importOriginal<typeof import('@/api/client')>(),
  getPost, updatePost, createPost, getMySpacePermission: async () => ({ can_write: true }),
  listSpaces: async () => ['blog', 'notes', 'wiki'].map(slug => ({ slug, name: slug, space_type: slug })),
  listCategories: async () => [], listTags: async () => [], listPostsLight: async () => [], listPosts: async () => [], listLibModules: async () => [],
  getPostHistory: async () => [], getPostContributors: async () => ({ contributors: [], last_editor: null }), getSettings: async () => null,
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
  updatePost.mockReset().mockImplementation((...request: Parameters<PostServer['update']>) => server.update(...request))
})
afterEach(() => { vi.useRealTimers() })

async function open(space: string, fields: Record<string, unknown> = {}) {
  server = postServer(fields)
  getPost.mockReset().mockImplementation(server.get)
  const Page = { setup() { editor = usePostEditor(() => {}); return () => null } }
  const router = createRouter({ history: createWebHistory(), routes: [
    { path: '/', component: { render: () => null } }, { path: '/write/:space/:category/:slug', component: Page }, { path: '/s/:space/posts', component: { render: () => null } },
  ] })
  await router.push(noteRoute(space, 'ideas', 'due'))
  const wrapper = mount(RouterView, { global: { plugins: [router, createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  await flushPromises()
  return wrapper
}

/** Saves the way the space does: an article by its button, everything else by itself. */
async function save(space: string) {
  if (space === 'blog') {
    if (editor.postStatus.value === 'draft') editor.saveDraft()
    else editor.updatePublished()
  }
  await vi.advanceTimersByTimeAsync(5000)
}
/** The three fields of each request, as they are sent. */
const sent = () => updatePost.mock.calls.map(([,,, data]) => {
  const { title, visibility, draft, publish_at } = JSON.parse(JSON.stringify(data))
  return Object.fromEntries(Object.entries({ title, visibility, draft, publish_at }).filter(([, value]) => value !== undefined))
})

describe.each(['blog', 'notes', 'wiki'])('a post in %s', space => {
  it.each([
    ['public', {}], ['private', { visibility: 'private' }], ['scheduled', { publish_at: later }], ['public since its time', { publish_at: passed }],
    ['a draft', { draft: true }], ['blocked', { publish_at: passed, schedule_blocked: true }], ['a blocked draft', { publish_at: passed, schedule_blocked: true, draft: true }],
    ['blocked and of another author', { publish_at: passed, schedule_blocked: true, limited_editing: true }],
  ])('that is %s sends only its text when only that changed', async (_, fields) => {
    await open(space, fields)
    for (const title of ['Edited', 'Edited again']) {
      state.title.value = title
      await flushPromises()
      await save(space)
    }
    expect(sent()).toEqual([{ title: 'Edited' }, { title: 'Edited again' }])
  })

  it('sends a changed visibility once, and again when the save failed', async () => {
    await open(space)
    updatePost.mockRejectedValueOnce(new HttpError('Disk full', 500))
    state.visibility.value = 'private'
    await flushPromises()
    await save(space)
    updatePost.mockClear()
    state.title.value = 'Edited'
    await flushPromises()
    await save(space)
    state.title.value = 'Edited again'
    await flushPromises()
    await save(space)
    expect(sent()).toEqual([{ title: 'Edited', visibility: 'private' }, { title: 'Edited again' }])
  })

  it.each<[string, Record<string, unknown>, Partial<PostFull>]>([
    ['published', { draft: true }, { draft: false }], ['made a draft', {}, { draft: true }],
    ['made private and scheduled', {}, { visibility: 'private', publish_at: later }],
  ])('shows after a save that somebody else has %s it, and does not undo that', async (_, before, now) => {
    await open(space, before)
    Object.assign(server.post, now)
    for (const title of ['One', 'Two']) {
      state.title.value = title
      await flushPromises()
      await save(space)
      expect([state.draft.value, state.visibility.value, state.publishAt.value]).toEqual([server.post.draft, server.post.visibility, server.post.publish_at ?? null])
      expect(editor.isDirty.value).toBe(false)
    }
    expect(sent()).toEqual([{ title: 'One' }, { title: 'Two' }])
    expect(server.post).toMatchObject({ draft: false, ...now })
    state.visibility.value = 'unlisted'
    await flushPromises()
    await save(space)
    expect(sent()[2]).toEqual({ title: 'Two', visibility: 'unlisted' })
  })

  it('keeps what the user changes while the save runs', async () => {
    await open(space)
    updatePost.mockImplementationOnce(async (...request: Parameters<PostServer['update']>) => {
      state.visibility.value = 'private'
      return server.update(...request)
    })
    state.title.value = 'One'
    await flushPromises()
    await save(space)
    state.title.value = 'Two'
    await flushPromises()
    await save(space)
    expect([state.visibility.value, server.post.visibility]).toEqual(['private', 'private'])
  })

  /** Leaves an unsaved copy of the post as `before`, and opens the post as it is `now`. */
  async function reopen(before: Record<string, unknown>, change: () => void, now: Record<string, unknown>) {
    const wrapper = await open(space, before)
    state.title.value = 'Edited'
    change()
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
    expect(sent()).toEqual([{ title: 'Edited' }])
    state.visibility.value = 'unlisted'
    await flushPromises()
    await save(space)
    expect(sent()[1]).toEqual({ title: 'Edited', visibility: 'unlisted' })
  })

  it('sends the visibility that was changed in a local copy', async () => {
    await reopen({}, () => { state.visibility.value = 'private' }, { body: 'Text of somebody else' })
    await save(space)
    expect(sent()).toEqual([{ title: 'Edited', visibility: 'private' }])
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

/** Without a time in the request, the server publishes a draft at once. */
it.each([['requestSchedule', later], ['requestPublish', '']] as const)('sends draft state and time after %s', async (action, time) => {
  await open('blog', { draft: true, publish_at: later })
  editor[action]()
  editor.confirmPublish()
  await flushPromises()
  expect(sent()).toEqual([{ title: 'Due', draft: false, publish_at: time }])
})

it.each([['without a time', null, {}], ['with a time, which goes', later, { publish_at: '' }]])('sends the draft state when an article %s becomes a draft', async (_, publish_at, time) => {
  await open('blog', { publish_at })
  editor.saveDraft()
  await flushPromises()
  expect(sent()).toEqual([{ title: 'Due', draft: true, ...time }])
})

it('sends a new time of an article once', async () => {
  await open('blog', { publish_at: later })
  state.publishAt.value = other
  await flushPromises()
  await save('blog')
  state.title.value = 'Edited'
  await save('blog')
  expect(sent()).toEqual([{ title: 'Due', draft: false, publish_at: other }, { title: 'Edited' }])
})

/** The scheduler makes a blocked article a draft when its time passes. */
it.each([['Update', () => editor.updatePublished()], ['Schedule', () => { editor.requestSchedule(); editor.confirmPublish() }]])('schedules an article for a new time with %s after the server made it a draft', async (_, act) => {
  await open('blog', { publish_at: passed, schedule_blocked: true })
  server.post.draft = true
  state.publishAt.value = later
  await flushPromises()
  act()
  await flushPromises()
  expect(server.post).toMatchObject({ draft: false, publish_at: later })
  expect(editor.postStatus.value).toBe('scheduled')
})

describe.each(['blog', 'notes', 'wiki'])('a save in %s that got no answer', space => {
  /** The server stores the next request, and the answer is lost. */
  function loseAnswer() {
    updatePost.mockImplementationOnce(async (...request: Parameters<PostServer['update']>) => {
      await server.update(...request)
      throw new TypeError('Failed to fetch')
    })
  }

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

  it('is sent again when the server did not store it', async () => {
    await open(space, { visibility: 'private' })
    updatePost.mockRejectedValueOnce(new TypeError('Failed to fetch'))
    state.visibility.value = 'public'
    await flushPromises()
    await save(space)
    state.title.value = 'Edited'
    await flushPromises()
    await save(space)
    expect(server.post).toMatchObject({ title: 'Edited', visibility: 'public' })
  })

  it('sends nothing while the post cannot be read, and still knows what the user changed', async () => {
    await open(space, { visibility: 'private' })
    loseAnswer()
    state.visibility.value = 'public'
    await flushPromises()
    await save(space)
    updatePost.mockClear()
    getPost.mockRejectedValueOnce(new TypeError('Failed to fetch'))
    state.visibility.value = 'private'
    await flushPromises()
    await save(space)
    expect([sent(), editor.saveState.value, editor.error.value]).toEqual([[], 'error', 'Failed to fetch'])
    editor.updatePublished()
    await flushPromises()
    expect(server.post.visibility).toBe('private')
  })

  it.each([400, 403, 409])('reads nothing again after a refusal with %s', async status => {
    await open(space)
    updatePost.mockRejectedValueOnce(new HttpError('Refused', status))
    for (const title of ['One', 'Two']) {
      state.title.value = title
      await flushPromises()
      await save(space)
    }
    expect([getPost.mock.calls.length, server.post.title]).toEqual([1, 'Two'])
  })

  it.each([['scheduled', { publish_at: later }], ['blocked', { publish_at: passed, schedule_blocked: true }]])('leaves a page that was %s published after Publish now', async (_, fields) => {
    await open(space, fields)
    loseAnswer()
    editor.requestPublish()
    editor.confirmPublish()
    await flushPromises()
    expect(server.post.publish_at).toBeNull()
    updatePost.mockClear()
    state.title.value = 'Edited'
    await flushPromises()
    await save(space)
    expect(sent()).toEqual([{ title: 'Edited' }])
    expect([server.post.publish_at, state.publishAt.value, editor.publishTime.value, editor.scheduleBlocked.value]).toEqual([null, null, null, false])
  })
})

it('leaves an article published when its text is saved as a draft after Publish got no answer', async () => {
  await open('blog', { draft: true })
  updatePost.mockImplementationOnce(async (...request: Parameters<PostServer['update']>) => {
    await server.update(...request)
    throw new TypeError('Failed to fetch')
  })
  editor.requestPublish()
  editor.confirmPublish()
  await flushPromises()
  state.title.value = 'Edited'
  editor.saveDraft()
  await flushPromises()
  expect(server.post).toMatchObject({ title: 'Edited', draft: false })
  expect(editor.postStatus.value).toBe('published')
})
