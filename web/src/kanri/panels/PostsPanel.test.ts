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
  listReadablePosts: vi.fn(), listSpacePosts: vi.fn(), listSpaces: vi.fn(), listTags: vi.fn(),
  deletePost: vi.fn(), movePost: vi.fn(), updatePost: vi.fn(), getMySpacePermission: vi.fn(), getSettings: vi.fn(),
}))
vi.mock('@/api/client', () => api)
const postLists = vi.hoisted(() => ({ listEveryBlockedPost: vi.fn() }))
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
  api.listReadablePosts.mockResolvedValue(listed)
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
    api.listReadablePosts.mockResolvedValue([post('a', 'A title')])
    api.listSpacePosts.mockResolvedValue([post('a', 'A title')])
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
    api.listSpacePosts.mockResolvedValue([post('a', 'A title')])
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
    api.listReadablePosts.mockResolvedValue(posts)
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
    api.listReadablePosts.mockReturnValue(new Promise(() => {}))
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
    api.listReadablePosts.mockRejectedValue(new Error('Database is unavailable.'))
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

describe('PostsPanel Schedule blocked filter', () => {
  const blocked = (slug: string, title: string): PostEntry => ({ ...post(slug, title), draft: true, limited_editing: true, status: { state: 'scheduleBlocked', draftDiffers: false, liveChanged: false, scheduledFor: '2026-12-26T09:00:00Z', invalidPublishAt: null, draftSavedAt: null, live: null } })
  type Panel = Awaited<ReturnType<typeof render>>
  async function choose(wrapper: Panel, status: string) {
    wrapper.getComponent(ContentFilterBar).vm.$emit('update:filterStatus', status)
    await flushPromises()
  }

  it('lists every blocked post the server names, also one the first page does not hold', async () => {
    postLists.listEveryBlockedPost.mockResolvedValue([blocked('a', 'A title'), blocked('z', 'Z title')])
    const wrapper = await render([])
    expect(wrapper.getComponent(ContentFilterBar).props('statusOptions')).toContainEqual({ name: 'Schedule blocked', slug: 'scheduleBlocked' })
    expect(postLists.listEveryBlockedPost).not.toHaveBeenCalled()

    await choose(wrapper, 'scheduleBlocked')
    expect(postLists.listEveryBlockedPost.mock.calls).toEqual([[null]])
    expect(rowTitles(wrapper).sort()).toEqual(['A title', 'Z title'])
    expect(wrapper.get('[data-testid="page-header-count"]').text()).toBe('2 of 2 posts')
    const pill = wrapper.getComponent(FilterPill)
    expect([pill.props('color'), pill.text()]).toEqual(['warning', expect.stringContaining('Schedule blocked')])
    for (const [status, color] of [['invalidPublishAt', 'warning'], ['scheduled', 'scheduled'], ['draft', 'gray'], ['published', 'gray']]) {
      await choose(wrapper, status!)
      expect(wrapper.getComponent(FilterPill).props('color'), status).toBe(color)
    }

    await choose(wrapper, '')
    expect(rowTitles(wrapper).sort()).toEqual(['A title', 'B title', 'C title'])
  })

  it('asks for the posts of its own space only', async () => {
    api.listSpacePosts.mockResolvedValue([post('a', 'A title')])
    api.listTags.mockResolvedValue([])
    api.getSettings.mockResolvedValue({ config: {} })
    postLists.listEveryBlockedPost.mockResolvedValue([])
    const wrapper = mount(PostsPanel, {
      props: { scope: { slug: 'news', name: 'News', space_type: 'blog' } as SpaceInfo },
      global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { Teleport: true, RouterLink: RouterLinkStub } },
    })
    await flushPromises()
    await choose(wrapper, 'scheduleBlocked')
    expect(postLists.listEveryBlockedPost.mock.calls).toEqual([['news']])
    expect(wrapper.get('[data-testid="kanri-posts-empty"]').text()).toBe('No matching posts.')
  })

  it('removes a deleted post from the filtered and the whole list', async () => {
    postLists.listEveryBlockedPost.mockResolvedValue([{ ...blocked('a', 'A title'), limited_editing: undefined }])
    api.deletePost.mockResolvedValue({ deleted: 'a' })
    const wrapper = await render([])
    await choose(wrapper, 'scheduleBlocked')
    await wrapper.get('input[aria-label="Select A title"]').setValue(true)
    await wrapper.findAll('.post-selection button').find(b => b.text() === 'Trash')!.trigger('click')
    await wrapper.get('[data-testid="confirm-modal-confirm"]').trigger('click')
    await flushPromises()
    expect(rowTitles(wrapper)).toEqual([])
    await choose(wrapper, '')
    expect(rowTitles(wrapper).sort()).toEqual(['B title', 'C title'])
  })

  it('takes a post out of the list once a quick edit published it', async () => {
    const published = { ...post('a', 'A title'), status: { ...blocked('a', 'A title').status!, state: 'published' as const, scheduledFor: null } }
    postLists.listEveryBlockedPost.mockResolvedValueOnce([blocked('a', 'A title'), blocked('b', 'B title')]).mockResolvedValue([blocked('b', 'B title')])
    const wrapper = await render([])
    await choose(wrapper, 'scheduleBlocked')
    api.updatePost.mockResolvedValue(post('a', 'A title'))
    api.listReadablePosts.mockResolvedValue([published])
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

    api.listReadablePosts.mockRejectedValueOnce(new Error('offline'))
    await table.props('savePost')(before[0]!, { draft: false })
    expect(states()).toEqual([['a', 'scheduleBlocked', true], ['b', 'scheduleBlocked', true], ['c', undefined, undefined]])

    const scheduled = { ...post('b', 'B title'), status: { ...before[1]!.status!, state: 'scheduled' as const } }
    api.listReadablePosts.mockResolvedValue([scheduled])
    await table.props('savePost')(before[1]!, { draft: false })
    await table.props('savePost')(before[0]!, { draft: false })
    await table.props('savePost')(before[2]!, { title: 'Edited' })
    expect(states()).toEqual([['b', 'scheduled', undefined], ['c', undefined, undefined]])
  })

  it('keeps the filter bar when the posts cannot be loaded, and loads them on Retry', async () => {
    postLists.listEveryBlockedPost.mockRejectedValueOnce(new Error('Database is unavailable.')).mockResolvedValueOnce([blocked('a', 'A title')])
    const wrapper = await render([])
    await choose(wrapper, 'scheduleBlocked')
    expect(wrapper.text()).toContain('Database is unavailable.')
    expect(wrapper.text()).not.toContain('No matching posts.')
    expect(wrapper.findComponent(ContentFilterBar).exists()).toBe(true)
    await wrapper.findAll('button').find(b => b.text() === 'Retry')!.trigger('click')
    await flushPromises()
    expect(wrapper.text()).not.toContain('Database is unavailable.')
    expect(rowTitles(wrapper)).toEqual(['A title'])
    expect(api.listReadablePosts).toHaveBeenCalledOnce()
  })
})

it('says Saved once when the editor closed a post after saving it', async () => {
  history.replaceState({ ...history.state, saved: true }, '')
  expect((await render([])).get('[data-testid="kanri-posts-saved"]').text()).toBe('Saved')
  expect((await render([])).find('[data-testid="kanri-posts-saved"]').exists()).toBe(false)
})
