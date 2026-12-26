/** The label and the buttons of a wiki page, a note or an article that a publish time hides, with the real editor behind them. */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createRouter, createWebHistory, RouterView } from 'vue-router'
import Badge from '@/components/ui/Badge.vue'
import EditorTabStrip from '@/components/editor/EditorTabStrip.vue'
import ManuscriptHead from '@/components/editor/ManuscriptHead.vue'
import PublishConfirmModal from '@/components/editor/PublishConfirmModal.vue'
import en from '@/i18n/locales/en.json'
import { HttpError } from '@/api/http-error'
import { useAuth } from '@/composables/useAuth'
import { useEditorState } from '@/composables/useEditorState'
import { noteRoute } from '@/utils/note-paths'
import { postServer, type PostServer } from '@/utils/post-server-test-fixtures'
import { formatDateTime } from '@/utils/time-format'
import EditorDocument from './EditorDocument.vue'

const { getPost, updatePost, permission } = vi.hoisted(() => ({ getPost: vi.fn(), updatePost: vi.fn(), permission: vi.fn() }))
vi.mock('@/api/client', async importOriginal => ({
  ...await importOriginal<typeof import('@/api/client')>(),
  getPost, updatePost, getMySpacePermission: permission,
  listSpaces: async () => [{ slug: 'notes', name: 'My notes', space_type: 'notes' }, { slug: 'wiki', name: 'Team wiki', space_type: 'wiki' }, { slug: 'blog', name: 'Blog', space_type: 'blog' }],
  listCategories: async () => [], listTags: async () => [], listPostsLight: async () => [], listPosts: async () => [], listLibModules: async () => [],
  getPostHistory: async () => [], getPostContributors: async () => ({ contributors: [], last_editor: null }), getSettings: async () => null,
}))
enableAutoUnmount(afterEach)

const later = '2099-01-01T09:30:00Z', passed = '2026-10-01T09:30:00Z', entered = '2099-02-03T10:15'
const enteredTime = new Date(entered).toISOString()
const scheduled = { publish_at: later }, blocked = { publish_at: passed, schedule_blocked: true }
const blockedLater = { publish_at: later, schedule_blocked: true }, administrator = { ...blocked, limited_editing: true }

let server: PostServer
const answer = (...request: Parameters<PostServer['update']>) => server.update(...request)

beforeEach(() => {
  localStorage.clear()
  useAuth().user.value = { id: 1, username: 'writer', role: 'user' }
  vi.useRealTimers()
  updatePost.mockReset().mockImplementation(answer)
  permission.mockReset().mockResolvedValue({ can_write: true })
})

async function open(fields: Record<string, unknown>, space = 'wiki') {
  server = postServer({ visibility: 'unlisted', ...fields })
  getPost.mockReset().mockImplementation(server.get)
  const router = createRouter({ history: createWebHistory(), routes: [
    { path: '/', component: { render: () => null } }, { path: '/write/:space/:category/:slug', alias: '/editor/:space/:category/:slug', component: EditorDocument }, { path: '/s/:space/posts', component: { render: () => null } },
  ] })
  await router.push(noteRoute(space, 'ideas', 'due'))
  const real = ['EditorTabStrip', 'NoteHead', 'WikiPageHead', 'ManuscriptHead', 'ScheduleDialog', 'ManagedEditorDialog', 'ReasonButton', 'PostStatusPill', 'Badge', 'EditorErrorBar', 'EditorDocument', 'RouterView']
  const wrapper = mount(RouterView, { shallow: true, attachTo: document.body, global: { plugins: [router, createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: Object.fromEntries(real.map(name => [name, false])) } })
  await flushPromises()
  const button = (text: string) => wrapper.findAll('.save-actions button').find(item => item.text() === text)
  const dialog = () => wrapper.find('dialog')
  return {
    router, wrapper, button, dialog,
    label: () => wrapper.findAllComponents(Badge).map(badge => [badge.props('variant'), badge.text()]),
    buttons: () => wrapper.findAll('.save-actions button').map(item => item.text()),
    field: () => dialog().get<HTMLInputElement>('input[type="datetime-local"]'),
    confirm: () => dialog().findAll('button').find(item => item.text() === 'Schedule')!,
    /** Opens the dialog, enters `time` and presses Schedule. */
    async schedule(time?: string) {
      await button('Schedule')!.trigger('click')
      if (time) await this.field().setValue(time)
      await this.confirm().trigger('click')
      await flushPromises()
    },
    error: () => wrapper.find('[data-testid="editor-error"]'),
  }
}
type Page = Awaited<ReturnType<typeof open>>
const sent = () => updatePost.mock.calls.map(([,,, data]) => ({ title: data.title, draft: data.draft, publish_at: data.publish_at, ...(data.reschedule ? { reschedule: true } : {}) }))
const scheduledLabel = (time: string) => [['scheduled', `Scheduled: ${formatDateTime(time, 'en')}`]]
const blockedLabel = (time: string) => [['warning', `Schedule blocked: ${formatDateTime(time, 'en')}`]]
const publishRequest = { title: 'Due', draft: false, publish_at: '' }

const shownErrors = (page: Page) => page.wrapper.findAll('[data-testid="editor-error"]').filter(bar => bar.element.closest('[style*="display: none"]') === null)

it.each(['blog', 'wiki', 'notes'])('says on every tab in %s why the text was not saved, and names what the button does now', async space => {
  vi.useFakeTimers()
  const reason = space === 'blog' ? 'This article has been published in the meantime.' : 'The post has changed in the meantime.'
  const page = await open({ draft: true, visibility: 'public' }, space)
  const save = () => page.wrapper.getComponent(EditorTabStrip).vm.$emit('save-draft')
  for (const tab of ['settings', 'versions', 'attachments', 'editor']) {
    await page.wrapper.get(`[data-testid="tab-${tab}"]`).trigger('click')
    server.post.draft = false
    useEditorState().draft.value = true
    useEditorState().stored.value = { draft: true, publishAt: null, visibility: 'public' }
    useEditorState().title.value = 'Edited'
    await flushPromises()
    save()
    await flushPromises()
    expect([tab, shownErrors(page).map(bar => bar.text()), page.button('Save') !== undefined, page.button('Retry')])
      .toEqual([tab, [expect.stringContaining(reason)], true, undefined])
  }
  updatePost.mockRejectedValueOnce(new HttpError('Disk full', 500))
  page.wrapper.getComponent(EditorTabStrip).vm.$emit('update')
  await flushPromises()
  expect([shownErrors(page).map(bar => bar.text()), page.button('Retry') !== undefined]).toEqual([[expect.stringContaining('Disk full')], true])
  vi.useRealTimers()
})

describe.each(['wiki', 'notes'])('a page in %s', space => {
  it.each([
    ['scheduled', scheduled, scheduledLabel(later)], ['blocked', blocked, blockedLabel(passed)], ['blocked with a time to come', blockedLater, blockedLabel(later)],
    ['blocked and of another author', administrator, blockedLabel(passed)], ['blocked and made a draft', { ...blocked, draft: true }, blockedLabel(passed)],
  ])('that is %s has the label and both buttons for somebody who may publish it, and only the label for others', async (_, fields, label) => {
    const page = await open(fields, space)
    expect([page.label(), page.buttons()]).toEqual([label, ['Schedule', 'Publish now']])
    page.wrapper.unmount()
    permission.mockResolvedValue({ can_write: false })
    const reader = await open(fields, space)
    expect([reader.label(), reader.buttons()]).toEqual([label, []])
  })

  it.each([
    ['public', { publish_at: null }], ['public since its time', { publish_at: passed }], ['a draft', { publish_at: null, draft: true }],
    ['a draft with a time', { publish_at: later, draft: true }], ['unreadable', { publish_at: 'soon' }],
  ])('that is %s has neither label nor buttons', async (_, fields) => {
    const page = await open(fields, space)
    expect([page.label(), page.buttons()]).toEqual([[], []])
  })

  it('that is scheduled loses the label and the buttons at its time while it is open', async () => {
    vi.useFakeTimers()
    try {
      const time = new Date(Date.now() + 60_000).toISOString()
      const page = await open({ publish_at: time }, space)
      expect([page.label(), page.buttons()]).toEqual([scheduledLabel(time), ['Schedule', 'Publish now']])
      await vi.advanceTimersByTimeAsync(60_000)
      expect([page.label(), page.buttons()]).toEqual([[], []])
    } finally { vi.useRealTimers() }
  })

  it('names the page, its space and its visibility in the dialog and closes it without a request', async () => {
    const page = await open(scheduled, space)
    await page.button('Schedule')!.trigger('click')
    expect(page.dialog().get('h2').text()).toBe(space === 'wiki' ? 'Schedule page' : 'Schedule note')
    for (const text of ['Due', space === 'wiki' ? 'Team wiki' : 'My notes', 'Unlisted', 'Publication time']) expect(page.dialog().text()).toContain(text)
    await page.dialog().findAll('button').find(item => item.text() === 'Cancel')!.trigger('click')
    expect([page.dialog().exists(), updatePost.mock.calls.length]).toEqual([false, 0])
  })

  it.each([['scheduled', scheduled, true], ['blocked with a time to come', blockedLater, true], ['blocked with a time that has passed', blocked, false]])('that is %s opens the dialog with its time (%s)', async (_, fields, filled) => {
    const page = await open(fields, space)
    await page.button('Schedule')!.trigger('click')
    expect(page.field().element.value === '' ? null : new Date(page.field().element.value).getTime()).toBe(filled ? Date.parse(later) : null)
    expect((page.confirm().element as HTMLButtonElement).disabled).toBe(!filled)
    await page.field().setValue(entered)
    expect((page.confirm().element as HTMLButtonElement).disabled).toBe(false)
    await page.field().setValue('')
    expect((page.confirm().element as HTMLButtonElement).disabled).toBe(true)
  })

  it.each([['scheduled', scheduled], ['blocked', blocked], ['blocked draft', { ...blocked, draft: true }]])('that is %s gets a new time and shows it without a reload', async (_, fields) => {
    const page = await open(fields, space)
    await page.schedule(entered)
    expect(sent()).toEqual([{ title: 'Due', draft: false, publish_at: enteredTime, reschedule: true }])
    expect([page.label(), page.buttons(), page.dialog().exists()]).toEqual([scheduledLabel(enteredTime), ['Schedule', 'Publish now'], false])
  })

  it('that is blocked is scheduled for the time it already has', async () => {
    const page = await open(blockedLater, space)
    await page.schedule()
    expect(sent()).toEqual([{ title: 'Due', draft: false, publish_at: later, reschedule: true }])
    expect(page.label()).toEqual(scheduledLabel(later))
  })

  it.each([['scheduled', scheduled], ['blocked', blocked], ['blocked draft', { ...blocked, draft: true }], ['blocked and of another author', administrator]])('that is %s is published at once and loses the label and the buttons', async (_, fields) => {
    const page = await open(fields, space)
    await page.button('Publish now')!.trigger('click')
    await flushPromises()
    expect(sent()).toEqual([publishRequest])
    expect([page.dialog().exists(), page.label(), page.buttons()]).toEqual([false, [], []])
    expect(page.router.currentRoute.value.path).toBe(`/write/${space}/ideas/due`)
  })

  it.each([
    ['Publish now', (page: Page) => page.button('Publish now')!.trigger('click'), publishRequest],
    ['Schedule', (page: Page) => page.schedule(entered), { title: 'Due', draft: false, publish_at: enteredTime, reschedule: true }],
  ])('saves waiting text before %s, and sends nothing more when that fails', async (_, act, request) => {
    // The page saves by itself half a second after typing, which a slow run would reach before the button.
    vi.useFakeTimers()
    for (const fields of [scheduled, blocked, { ...blocked, draft: true }]) {
      updatePost.mockReset().mockRejectedValueOnce(new HttpError('Disk full', 500)).mockImplementation(answer)
      const page = await open(fields, space)
      const label = page.label()
      const text = { title: 'Edited', draft: server.post.draft, publish_at: server.post.publish_at }
      useEditorState().title.value = 'Edited'
      await flushPromises()
      await act(page)
      await flushPromises()
      expect(sent()).toEqual([text])
      expect([page.error().text(), page.label(), page.wrapper.get('[data-testid="editor-save-status"]').text()]).toEqual([expect.stringContaining('Disk full'), label, 'Save failed'])
      updatePost.mockClear()
      await act(page)
      await flushPromises()
      expect(sent()).toEqual([text, { ...request, title: 'Edited' }])
      page.wrapper.unmount()
      localStorage.clear()
    }
  })

  it.each([
    ['Publish now', (page: Page) => page.button('Publish now')!.trigger('click')], ['Schedule', (page: Page) => page.schedule(entered)],
  ])('shows why the server refused %s on every tab, and keeps the label and the time', async (_, act) => {
    const page = await open(blocked, space)
    updatePost.mockRejectedValueOnce(new HttpError('Post author access required', 403))
    await act(page)
    await flushPromises()
    expect(page.error().text()).toContain('Post author access required')
    expect([page.label(), page.button('Schedule') !== undefined, page.button('Publish now') !== undefined]).toEqual([blockedLabel(passed), true, true])
    await page.wrapper.get('[data-testid="tab-settings"]').trigger('click')
    expect(page.wrapper.findAll('[data-testid="editor-error"]').filter(bar => bar.element.closest('[style*="display: none"]') === null)).toHaveLength(1)
    updatePost.mockClear()
    useEditorState().title.value = 'Edited'
    page.wrapper.getComponent(EditorTabStrip).vm.$emit('update')
    await flushPromises()
    expect(sent()).toEqual([{ title: 'Edited', draft: false, publish_at: passed }])
  })

  it('takes no second press while the requests run', async () => {
    const page = await open(blocked, space)
    const answers: Array<() => void> = []
    updatePost.mockImplementation((...request: Parameters<PostServer['update']>) => new Promise(resolve => { answers.push(() => resolve(answer(...request))) }))
    useEditorState().title.value = 'Edited'
    await flushPromises()
    await page.button('Publish now')!.trigger('click')
    const off = () => ['Schedule', 'Publish now'].map(text => (page.button(text)!.element as HTMLButtonElement).disabled)
    for (const request of [1, 2]) {
      await flushPromises()
      expect([off(), answers.length]).toEqual([[true, true], request])
      page.wrapper.getComponent(EditorTabStrip).vm.$emit('publish')
      answers[request - 1]!()
    }
    await flushPromises()
    expect([updatePost.mock.calls.length, page.buttons()]).toEqual([2, []])
  })

  it('is still published when its writer opens another page meanwhile', async () => {
    const page = await open(blocked, space)
    const answers: Array<() => void> = []
    updatePost.mockImplementation((...request: Parameters<PostServer['update']>) => new Promise(resolve => { answers.push(() => resolve(answer(...request))) }))
    useEditorState().title.value = 'Edited'
    await flushPromises()
    await page.button('Publish now')!.trigger('click')
    const going = page.router.push('/s/other/posts')
    await flushPromises()
    answers[0]!()
    await flushPromises()
    expect(page.router.currentRoute.value.path).toBe(`/write/${space}/ideas/due`)
    answers[1]!()
    await going
    expect([page.router.currentRoute.value.path, updatePost.mock.calls.length]).toEqual(['/s/other/posts', 2])
  })
})

it('goes back to the list when the new time hides the page of another author from an administrator', async () => {
  const page = await open(administrator)
  getPost.mockRejectedValue(new HttpError('Post not found', 404))
  await page.schedule(entered)
  expect([page.router.currentRoute.value.path, history.state.saved]).toEqual(['/s/wiki/posts', true])
})

it('publishes under the address it has while another one is only typed', async () => {
  const page = await open(blocked)
  const { title, customSlug, slugEditing } = useEditorState()
  title.value = 'Edited'
  customSlug.value = 'renamed'
  slugEditing.value = true
  await flushPromises()
  await page.button('Publish now')!.trigger('click')
  await flushPromises()
  expect(updatePost.mock.calls.map(([,, slug, data]) => [slug, data.slug, data.publish_at])).toEqual([['due', undefined, passed], ['due', undefined, '']])
  expect(page.router.currentRoute.value.path).toContain('/due')
})

describe('an article in the source editor', () => {
  it.each([
    ['blocked', blocked, true, ['Save', 'Publish now']], ['blocked with a time to come', blockedLater, true, ['Save', 'Publish now']], ['blocked and of another author', administrator, true, ['Save', 'Publish now']],
    ['blocked, for somebody without a role', blocked, false, ['Save']], ['scheduled', scheduled, true, ['Save']], ['published', { publish_at: null }, true, ['Save']],
    ['a draft', { draft: true, publish_at: null }, true, ['Save draft', 'Publish now']], ['a draft with a time', { draft: true, publish_at: later }, true, ['Save draft', 'Schedule']],
  ])('that is %s has its buttons', async (_, fields, mayWrite, buttons) => {
    permission.mockResolvedValue({ can_write: mayWrite })
    const page = await open(fields, 'blog')
    expect(page.buttons()).toEqual(buttons)
  })

  it('that somebody else has published is not shown as scheduled for a time that was not saved', async () => {
    const page = await open({ draft: true, visibility: 'private' }, 'blog')
    const head = page.wrapper.getComponent(ManuscriptHead)
    useEditorState().publishAt.value = later
    await flushPromises()
    Object.assign(server.post, { draft: false, visibility: 'public' })
    await page.button('Schedule')!.trigger('click')
    page.wrapper.getComponent(PublishConfirmModal).vm.$emit('confirm')
    await flushPromises()
    expect([server.post.publish_at, useEditorState().publishAt.value]).toEqual([undefined, later])
    expect([head.props('status'), head.props('publishedAt')]).toEqual(['published', '2026-10-27'])
    updatePost.mockRejectedValueOnce(new HttpError('Disk full', 500))
    await page.button('Save')!.trigger('click')
    expect(head.props('status')).toBe('published')
    await flushPromises()
    expect([head.props('status'), head.props('publishedAt'), page.buttons()]).toEqual(['published', '2026-10-27', ['Retry']])
    await page.button('Retry')!.trigger('click')
    await flushPromises()
    expect([server.post.publish_at, head.props('status'), head.props('publishedAt')]).toEqual([later, 'scheduled', later])
  })

  it.each([['its author', blocked], ['an administrator', administrator]])('that is blocked is published by %s after its text is saved', async (_, fields) => {
    const page = await open(fields, 'blog')
    useEditorState().title.value = 'Edited'
    await flushPromises()
    await page.button('Publish now')!.trigger('click')
    expect(updatePost).not.toHaveBeenCalled()
    page.wrapper.getComponent(PublishConfirmModal).vm.$emit('confirm')
    await flushPromises()
    expect(sent()).toEqual([{ title: 'Edited', draft: false, publish_at: passed }, { ...publishRequest, title: 'Edited' }])
    expect([useEditorState().scheduleBlocked.value, page.buttons()]).toEqual([false, ['Save']])
  })
})
