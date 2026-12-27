import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { RouterLinkStub, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { defineComponent, ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { PostEntry, SpaceInfo } from '@/api/types'
import PostTable from '@/components/content/PostTable.vue'
import ContentFilterBar from '@/components/content/ContentFilterBar.vue'
import FilterPill from '@/components/ui/FilterPill.vue'
import { SignedOutError } from '@/api/http-error'
import PostsPanel from './PostsPanel.vue'

const api = vi.hoisted(() => ({
  listSpaces: vi.fn(), listTags: vi.fn(),
  deletePost: vi.fn(), movePost: vi.fn(), updatePost: vi.fn(), getMySpacePermission: vi.fn(), getSettings: vi.fn(),
}))
vi.mock('@/api/client', () => api)
const postLists = vi.hoisted(() => ({ listEveryReadablePost: vi.fn(), listEverySpacePost: vi.fn(), findSpacePost: vi.fn() }))
vi.mock('@/api/post-lists', () => postLists)
vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))
vi.mock('@/composables/useLocale', () => ({ useLocale: () => ({ formatDate: (d: string) => d }) }))
vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ isAdmin }) }))

const isAdmin = ref(true)

enableAutoUnmount(afterEach)

// The move dialog loads spaces and categories itself; the stub only hands the
// chosen destination back the way the real dialog does.
const MoveModalStub = defineComponent({
  name: 'MoveModal',
  props: { posts: { type: Array, required: true }, loading: Boolean },
  emits: ['confirm', 'close'],
  template: '<div class="move-modal-stub" />',
})

function post(slug: string, title: string): PostEntry {
  return {
    slug, title, category: 'general', space: 'news',
    date: '2026-01-01', tags: [], draft: false, summary: null,
    content_type: 'post', publish_at: null, visibility: 'public',
    sticky: false, parent_category: null, parent_slug: null,
    license: null, cover: null, modified: null, last_editor: null,
  } as PostEntry
}

async function render(
  selectedTitles = ['A title', 'B title', 'C title'],
  listed = [post('a', 'A title'), post('b', 'B title'), post('c', 'C title')],
) {
  postLists.listEveryReadablePost.mockResolvedValue(listed)
  api.listTags.mockResolvedValue([])
  api.listSpaces.mockResolvedValue([])
  api.getSettings.mockResolvedValue({ config: {} })
  const wrapper = mount(PostsPanel, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { Teleport: true, RouterLink: RouterLinkStub, MoveModal: MoveModalStub },
    },
  })
  await flushPromises()
  for (const title of selectedTitles)
    await wrapper.get(`input[aria-label="Select ${title}"]`).setValue(true)
  return wrapper
}

const rowTitles = (wrapper: Awaited<ReturnType<typeof render>>) =>
  wrapper.findAll('tr.post-row .post-title').map(link => link.text())

beforeEach(() => {
  vi.clearAllMocks()
  postLists.findSpacePost.mockResolvedValue(undefined)
  isAdmin.value = true
})

describe('PostsPanel trash confirmation', () => {
  it.each([
    { role: 'admin', titles: ['A title'], message: "Move 'A title' to trash? You can restore it later." },
    { role: 'admin', titles: ['A title', 'B title'], message: 'Move 2 posts to trash? You can restore them later.' },
    { role: 'non-admin', titles: ['A title'], message: "Move 'A title' to trash? An admin can restore it." },
    { role: 'non-admin', titles: ['A title', 'B title'], message: 'Move 2 posts to trash? An admin can restore them.' },
  ])('tells a $role who can restore the selection ($message)', async ({ role, titles, message }) => {
    isAdmin.value = role === 'admin'
    const wrapper = await render(titles)
    await wrapper.findAll('.post-selection button').find(button => button.text() === 'Trash')!.trigger('click')

    expect(wrapper.text()).toContain(message)
    expect(api.deletePost).not.toHaveBeenCalled()
  })
})

describe('PostsPanel bulk actions', () => {
  it('deletes the other posts when one delete fails and lists the failure', async () => {
    api.deletePost.mockImplementation(async (_space: string, _category: string, slug: string) => {
      if (slug === 'b') throw new Error('Locked')
      return { deleted: slug }
    })
    const wrapper = await render()
    await wrapper.findAll('.post-selection button').find(b => b.text() === 'Trash')!.trigger('click')
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()

    expect(api.deletePost.mock.calls.map(call => call[2])).toEqual(['a', 'b', 'c'])
    expect(rowTitles(wrapper)).toEqual(['B title'])
    expect(wrapper.find('[data-testid="confirm-modal-confirm"]').exists()).toBe(false)
    expect(wrapper.text()).toContain('1 post could not be deleted.')
    expect(wrapper.findAll('li').map(li => li.text())).toEqual(['B title: Locked'])
  })

  it('moves the other posts when one move fails and lists the failure', async () => {
    api.movePost.mockImplementation(async (space: string, category: string, slug: string) => {
      if (slug === 'b') throw new Error('Locked')
      return { ...post(slug, slug), space, category }
    })
    const wrapper = await render()
    await wrapper.findAll('.post-selection button').find(b => b.text() === 'Move')!.trigger('click')
    wrapper.getComponent(MoveModalStub).vm.$emit('confirm', 'archive', 'old')
    await flushPromises()

    expect(api.movePost.mock.calls.map(call => call[2])).toEqual(['a', 'b', 'c'])
    const location = (title: string) => wrapper.findAll('tr.post-row')
      .find(row => row.find('.post-title').text() === title)!.get('.post-category').text()
    expect(location('A title')).toBe('archive/old')
    expect(location('B title')).toBe('news/general')
    expect(location('C title')).toBe('archive/old')
    expect(wrapper.findComponent(MoveModalStub).exists()).toBe(false)
    expect(wrapper.text()).toContain('1 post could not be moved.')
    expect(wrapper.findAll('li').map(li => li.text())).toEqual(['B title: Locked'])
  })

  it('stops at the first signed-out answer and lists every post it did not delete', async () => {
    api.deletePost.mockImplementation(async (_space: string, _category: string, slug: string) => {
      if (slug === 'b') throw new SignedOutError()
      return { deleted: slug }
    })
    const wrapper = await render()
    await wrapper.findAll('.post-selection button').find(b => b.text() === 'Trash')!.trigger('click')
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()

    expect(api.deletePost.mock.calls.map(call => call[2])).toEqual(['a', 'b'])
    expect(rowTitles(wrapper)).toEqual(['B title', 'C title'])
    expect(wrapper.text()).toContain('2 posts could not be deleted.')
    const reason = new SignedOutError().message
    expect(wrapper.findAll('li').map(li => li.text())).toEqual([`B title: ${reason}`, `C title: ${reason}`])
  })
})

describe('PostsPanel default license', () => {
  async function mountPanel(scope: SpaceInfo | null, spaces: SpaceInfo[]) {
    postLists.listEveryReadablePost.mockResolvedValue([post('a', 'A title')])
    postLists.listEverySpacePost.mockResolvedValue([post('a', 'A title')])
    api.listTags.mockResolvedValue([])
    api.listSpaces.mockResolvedValue(spaces)
    api.getSettings.mockResolvedValue({ config: { default_license: 'CC-BY-4.0' } })
    const wrapper = mount(PostsPanel, {
      props: { scope },
      global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { Teleport: true, RouterLink: RouterLinkStub } },
    })
    await flushPromises()
    return wrapper.getComponent(PostTable).props('defaultLicense') as (p: PostEntry) => string
  }
  const space = (fields: Partial<SpaceInfo>) => ({ slug: 'news', name: 'News', space_type: 'blog', ...fields }) as SpaceInfo

  it('names the license of the post space when it sets one', async () => {
    expect((await mountPanel(null, [space({ default_license: 'MIT' })]))(post('a', 'A'))).toBe('MIT')
  })

  it('names the instance license when the post space sets none', async () => {
    expect((await mountPanel(null, [space({})]))(post('a', 'A'))).toBe('CC BY 4.0')
  })

  it('uses the scope space in scope mode', async () => {
    expect((await mountPanel(space({ default_license: 'MIT' }), []))(post('a', 'A'))).toBe('MIT')
  })
})

describe('PostsPanel header', () => {
  it('starts with one Posts header holding the count and the New post button', async () => {
    const wrapper = await render()
    expect(wrapper.findAll('h1')).toHaveLength(1)
    expect(wrapper.get('h1').text()).toBe('Posts')
    expect(wrapper.get('[data-testid="page-header-count"]').text()).toBe('3 posts')
    expect(wrapper.find('.posts-head').exists()).toBe(false)
    expect(wrapper.find('[data-testid="kanri-posts-new"]').exists()).toBe(false)
  })

  it('puts New post in the header, as a filled button, when the scope can write', async () => {
    postLists.listEverySpacePost.mockResolvedValue([post('a', 'A title')])
    api.listTags.mockResolvedValue([])
    api.listSpaces.mockResolvedValue([])
    api.getSettings.mockResolvedValue({ config: {} })
    const scope = { slug: 'news', name: 'News', description: null, space_type: 'blog' } as SpaceInfo
    const wrapper = mount(PostsPanel, {
      props: { scope, canWrite: true },
      global: {
        plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
        stubs: { Teleport: true, RouterLink: RouterLinkStub },
      },
    })
    await flushPromises()
    const button = wrapper.get('h1').element.closest('div.flex-wrap')!.querySelector('[data-testid="kanri-posts-new"]')!
    expect(button.textContent!.trim()).toBe('New post')
    expect(button.classList.contains('btn-primary')).toBe(true)
  })
})

describe('PostsPanel empty and filter states', () => {
  async function mountList(posts: PostEntry[]) {
    postLists.listEveryReadablePost.mockResolvedValue(posts)
    api.listTags.mockResolvedValue([])
    api.listSpaces.mockResolvedValue([])
    api.getSettings.mockResolvedValue({ config: {} })
    const wrapper = mount(PostsPanel, {
      global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { Teleport: true, RouterLink: RouterLinkStub } },
    })
    return wrapper
  }

  it('hides the filter bar and says "No posts yet." when there are no posts', async () => {
    const wrapper = await mountList([])
    await flushPromises()
    expect(wrapper.findComponent(ContentFilterBar).exists()).toBe(false)
    expect(wrapper.get('h1').text()).toBe('Posts')
    expect(wrapper.text()).toContain('No posts yet.')
    const line = wrapper.get('[data-testid="kanri-posts-empty"]')
    expect(line.text()).toBe('No posts yet.')
    expect(line.classes()).toContain('py-4')
    expect(line.find('.text-3xl').exists()).toBe(false)
  })

  it('shows the filter bar once there is a post', async () => {
    const wrapper = await mountList([post('a', 'A title')])
    await flushPromises()
    expect(wrapper.findComponent(ContentFilterBar).exists()).toBe(true)
  })

  it('keeps the bar and says "No matching posts." when the filters match nothing', async () => {
    const wrapper = await mountList([post('a', 'A title')])
    await flushPromises()
    wrapper.getComponent(ContentFilterBar).vm.$emit('update:search', 'zzz-no-such-title')
    await flushPromises()
    expect(wrapper.findComponent(ContentFilterBar).exists()).toBe(true)
    expect(wrapper.get('[data-testid="kanri-posts-empty"]').text()).toBe('No matching posts.')
    expect(wrapper.text()).not.toContain('No posts yet.')
  })

  it('hides the filter bar while the list loads', async () => {
    postLists.listEveryReadablePost.mockReturnValue(new Promise(() => {}))
    api.listTags.mockResolvedValue([])
    api.listSpaces.mockResolvedValue([])
    api.getSettings.mockResolvedValue({ config: {} })
    const wrapper = mount(PostsPanel, {
      global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { Teleport: true, RouterLink: RouterLinkStub } },
    })
    await flushPromises()
    expect(wrapper.text()).toContain('Loading posts')
    expect(wrapper.findComponent(ContentFilterBar).exists()).toBe(false)
  })

  it('hides the filter bar when the load fails and keeps Retry', async () => {
    postLists.listEveryReadablePost.mockRejectedValue(new Error('Database is unavailable.'))
    api.listTags.mockResolvedValue([])
    api.listSpaces.mockResolvedValue([])
    api.getSettings.mockResolvedValue({ config: {} })
    const wrapper = mount(PostsPanel, {
      global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { Teleport: true, RouterLink: RouterLinkStub } },
    })
    await flushPromises()
    expect(wrapper.findComponent(ContentFilterBar).exists()).toBe(false)
    expect(wrapper.text()).toContain('Database is unavailable.')
    expect(wrapper.findAll('button').some(b => b.text() === 'Retry')).toBe(true)
    expect(wrapper.text()).not.toContain('No posts yet.')
  })
})

describe('PostsPanel list', () => {
  const global = { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { Teleport: true, RouterLink: RouterLinkStub } }

  it('asks for every post, in all spaces and in one space', async () => {
    await render([])
    expect(postLists.listEveryReadablePost).toHaveBeenCalledOnce()
    expect(postLists.listEverySpacePost).not.toHaveBeenCalled()

    postLists.listEverySpacePost.mockResolvedValue([post('a', 'A title')])
    mount(PostsPanel, { props: { scope: { slug: 'news', name: 'News', space_type: 'blog' } as SpaceInfo }, global })
    await flushPromises()
    expect(postLists.listEverySpacePost.mock.calls).toEqual([['news']])
    expect(postLists.listEveryReadablePost).toHaveBeenCalledOnce()
  })

  it('loads the posts again on Retry', async () => {
    postLists.listEveryReadablePost.mockRejectedValueOnce(new Error('Database is unavailable.')).mockResolvedValueOnce([post('a', 'A title')])
    api.listTags.mockResolvedValue([])
    api.listSpaces.mockResolvedValue([])
    api.getSettings.mockResolvedValue({ config: {} })
    const wrapper = mount(PostsPanel, { global })
    await flushPromises()
    expect(rowTitles(wrapper)).toEqual([])
    await wrapper.findAll('button').find(b => b.text() === 'Retry')!.trigger('click')
    await flushPromises()
    expect(wrapper.text()).not.toContain('Database is unavailable.')
    expect(rowTitles(wrapper)).toEqual(['A title'])
  })

  const withState = (slug: string, title: string, state: 'draft' | 'published'): PostEntry => ({ ...post(slug, title), status: { state, draftDiffers: false, liveChanged: false, scheduledFor: null, invalidPublishAt: null, draftSavedAt: null, live: null } })

  it('ignores the state read after an older edit of the same post', async () => {
    const draft = withState('a', 'A title', 'draft')
    const wrapper = await render([], [draft])
    const table = wrapper.getComponent(PostTable)
    api.updatePost.mockResolvedValue(post('a', 'A title'))
    let answerFirst!: (post: PostEntry) => void
    postLists.findSpacePost
      .mockReturnValueOnce(new Promise<PostEntry>(resolve => { answerFirst = resolve }))
      .mockResolvedValueOnce(withState('a', 'A title', 'published'))
    const first = table.props('savePost')(draft, { title: 'A title' })
    await flushPromises()
    await table.props('savePost')(draft, { draft: false })
    answerFirst(draft)
    await first
    expect(table.props('posts')[0]!.status?.state).toBe('published')
  })

  it('keeps a post published after later edits, while the list still has it as a draft', async () => {
    const drafts = [withState('a', 'A title', 'draft'), withState('b', 'B title', 'draft')]
    const wrapper = await render([], drafts)
    const table = wrapper.getComponent(PostTable)
    const states = () => table.props('posts').map((p: PostEntry) => [p.slug, p.status?.state])
    api.updatePost.mockImplementation(async (_space, _category, slug: string) => post(slug, 'Edited'))
    postLists.findSpacePost.mockImplementation(async ({ slug }: PostEntry) => withState(slug, 'Edited', 'draft'))
    await table.props('savePost')(drafts[0]!, { draft: false })
    await table.props('savePost')(drafts[1]!, { title: 'Edited' })
    await table.props('savePost')(drafts[0]!, { title: 'Edited' })
    expect(states()).toEqual([['a', 'published'], ['b', 'draft']])
    expect(postLists.findSpacePost.mock.lastCall![0]).toMatchObject({ space: 'news', category: 'general', slug: 'a' })
    expect(postLists.listEveryReadablePost).toHaveBeenCalledOnce()

    // Someone unpublished it elsewhere: the answer to a save has the stored draft state.
    api.updatePost.mockResolvedValue({ ...post('a', 'Edited'), draft: true })
    await table.props('savePost')(drafts[0]!, { title: 'Edited' })
    expect(states()).toEqual([['a', 'draft'], ['b', 'draft']])
  })

  it('keeps a published post published when it is moved and edited before the lists have it', async () => {
    const draft = withState('a', 'A title', 'draft')
    const wrapper = await render([], [draft])
    const table = wrapper.getComponent(PostTable)
    api.updatePost.mockResolvedValue(post('a', 'A title'))
    api.movePost.mockResolvedValue({})
    postLists.findSpacePost.mockResolvedValue(draft)
    await table.props('savePost')(draft, { draft: false })
    table.vm.$emit('move', [table.props('posts')[0]!])
    await flushPromises()
    wrapper.getComponent(MoveModalStub).vm.$emit('confirm', 'news', 'archive')
    await flushPromises()
    const moved = table.props('posts')[0]!
    api.updatePost.mockResolvedValue({ ...post('a', 'Edited'), category: 'archive' })
    postLists.findSpacePost.mockResolvedValue({ ...draft, category: 'archive' })
    await table.props('savePost')(moved, { title: 'Edited' })
    expect([table.props('posts')[0]!.category, table.props('posts')[0]!.status?.state]).toEqual(['archive', 'published'])
  })
})

describe('PostsPanel Schedule blocked filter', () => {
  const blocked = (slug: string, title: string): PostEntry => ({ ...post(slug, title), draft: true, limited_editing: true, status: { state: 'scheduleBlocked', draftDiffers: false, liveChanged: false, scheduledFor: '2026-12-26T09:00:00Z', invalidPublishAt: null, draftSavedAt: null, live: null } })
  type Panel = Awaited<ReturnType<typeof render>>
  async function choose(wrapper: Panel, status: string) {
    wrapper.getComponent(ContentFilterBar).vm.$emit('update:filterStatus', status)
    await flushPromises()
  }

  it('filters the loaded list, without another request', async () => {
    const wrapper = await render([], [blocked('a', 'A title'), post('b', 'B title'), blocked('z', 'Z title')])
    expect(wrapper.getComponent(ContentFilterBar).props('statusOptions')).toContainEqual({ name: 'Schedule blocked', slug: 'scheduleBlocked' })

    await choose(wrapper, 'scheduleBlocked')
    expect(rowTitles(wrapper).sort()).toEqual(['A title', 'Z title'])
    expect(wrapper.get('[data-testid="page-header-count"]').text()).toBe('2 of 3 posts')
    const pill = wrapper.getComponent(FilterPill)
    expect([pill.props('color'), pill.text()]).toEqual(['warning', expect.stringContaining('Schedule blocked')])
    for (const [status, color] of [['invalidPublishAt', 'warning'], ['scheduled', 'scheduled'], ['draft', 'gray'], ['published', 'gray']]) {
      await choose(wrapper, status!)
      expect(wrapper.getComponent(FilterPill).props('color'), status).toBe(color)
    }

    await choose(wrapper, '')
    expect(rowTitles(wrapper).sort()).toEqual(['A title', 'B title', 'Z title'])
    expect(postLists.listEveryReadablePost).toHaveBeenCalledOnce()
  })

  it('takes a post out of the list once a quick edit published it', async () => {
    const published = { ...post('a', 'A title'), status: { ...blocked('a', 'A title').status!, state: 'published' as const, scheduledFor: null } }
    const wrapper = await render([], [blocked('a', 'A title'), blocked('b', 'B title')])
    await choose(wrapper, 'scheduleBlocked')
    api.updatePost.mockResolvedValue(post('a', 'A title'))
    postLists.findSpacePost.mockResolvedValue(published)
    await wrapper.getComponent(PostTable).props('savePost')(blocked('a', 'A title'), { draft: false })
    await flushPromises()
    expect(rowTitles(wrapper)).toEqual(['B title'])
    await choose(wrapper, '')
    expect(wrapper.getComponent(PostTable).props('posts').find((p: PostEntry) => p.slug === 'a')?.status?.state).toBe('published')
  })

  it('shows the new state of a post after a quick edit ended its block, or removes a post that the edit hid', async () => {
    const before = [blocked('a', 'A title'), blocked('b', 'B title'), post('c', 'C title')]
    const wrapper = await render([], before)
    const table = wrapper.getComponent(PostTable)
    const states = () => table.props('posts').map((p: PostEntry) => [p.slug, p.status?.state, p.limited_editing]).sort()
    api.updatePost.mockImplementation(async (_space, _category, slug: string) => post(slug, 'Edited'))

    postLists.findSpacePost.mockRejectedValueOnce(new Error('offline'))
    await table.props('savePost')(before[0]!, { draft: false })
    expect(states()).toEqual([['a', 'scheduleBlocked', true], ['b', 'scheduleBlocked', true], ['c', undefined, undefined]])

    const scheduled = { ...post('b', 'B title'), status: { ...before[1]!.status!, state: 'scheduled' as const } }
    postLists.findSpacePost.mockImplementation(async ({ slug }: PostEntry) => slug === 'b' ? scheduled : undefined)
    await table.props('savePost')(before[1]!, { draft: false })
    await table.props('savePost')(before[0]!, { draft: false })
    await table.props('savePost')(before[2]!, { title: 'Edited' })
    expect(states()).toEqual([['b', 'scheduled', undefined], ['c', undefined, undefined]])
  })

  it('keeps a post that was moved while its state was read', async () => {
    const wrapper = await render(['A title'], [blocked('a', 'A title')])
    const table = wrapper.getComponent(PostTable)
    api.updatePost.mockResolvedValue(post('a', 'A title'))
    api.movePost.mockResolvedValue({})
    let answer!: (post: undefined) => void
    postLists.findSpacePost.mockReturnValueOnce(new Promise<undefined>(resolve => { answer = resolve }))
    const saved = table.props('savePost')(blocked('a', 'A title'), { title: 'A title' })
    await flushPromises()
    table.vm.$emit('move', [table.props('posts')[0]!])
    await flushPromises()
    wrapper.getComponent(MoveModalStub).vm.$emit('confirm', 'news', 'archive')
    await flushPromises()
    answer(undefined)
    await saved
    await flushPromises()
    expect(wrapper.findAll('tr.post-row .post-category').map(cell => cell.text())).toEqual(['news/archive'])
  })
})

it('says Saved once when the editor closed a post after saving it', async () => {
  history.replaceState({ ...history.state, saved: true }, '')
  expect((await render([])).get('[data-testid="kanri-posts-saved"]').text()).toBe('Saved')
  expect((await render([])).find('[data-testid="kanri-posts-saved"]').exists()).toBe(false)
})
