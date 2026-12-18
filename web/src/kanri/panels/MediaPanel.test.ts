import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// MediaPanel fetches its scope's media on mount. The space-change refetch is
// handled structurally by SpaceView's :key (which remounts the panel) — see
// SpaceView.test.ts — so the panel itself just needs to load the right space.
vi.mock('@/api/media', () => ({
  listMedia: vi.fn(),
  listSpaceMedia: vi.fn(),
  setMediaVisibility: vi.fn(),
}))
vi.mock('@/api/media-metadata', () => ({
  getMediaMetadata: vi.fn(),
  updateMediaMetadata: vi.fn(),
}))
vi.mock('@/api/media-tags', () => ({ getMediaTags: vi.fn().mockResolvedValue({ tags: [], rating: null, rating_options: [], can_edit: false, editable_lists: [] }), updateMediaTags: vi.fn(), searchMediaTagOptions: vi.fn() }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))

import MediaPanel from './MediaPanel.vue'
import MediaFileDetails from '@/components/media/MediaFileDetails.vue'
import { listMedia, listSpaceMedia, setMediaVisibility } from '@/api/media'
import { getMediaMetadata } from '@/api/media-metadata'

enableAutoUnmount(afterEach)

function space(slug: string) {
  return {
    slug, name: slug, space_type: 'blog', description: '',
    category_count: 0,
    theme: null, layout: null, cover: null,
    cover_remix_id: null, visibility: 'private' as const, default_visibility: null,
    default_license: null, backend_name: null, git_remote: null,
  }
}

const stubs = { EmptyState: true, LoadingPlaceholder: true, ErrorBanner: true }

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(listMedia).mockResolvedValue([] as never)
  vi.mocked(listSpaceMedia).mockResolvedValue([] as never)
  vi.mocked(getMediaMetadata).mockResolvedValue({ alt_text: 'A red bicycle', caption: null, focal: null, can_edit: true } as never)
})

const photo = { filename: 'gallery/photo.jpg', url: '/media/gallery/photo.jpg', size: 2048, content_type: 'image/jpeg', is_private: false }
const notes = { filename: 'gallery/notes.pdf', url: '/media/gallery/notes.pdf', size: 4096, content_type: 'application/pdf', is_private: true }

async function mountScoped(canEdit: boolean) {
  vi.mocked(listSpaceMedia).mockResolvedValue([photo, notes] as never)
  vi.mocked(getMediaMetadata).mockResolvedValue({ alt_text: 'A red bicycle', caption: null, focal: null, can_edit: canEdit } as never)
  const w = mount(MediaPanel, { props: { scope: space('gallery') }, global: { stubs } })
  await flushPromises()
  return w
}

async function selectFirstCard(w: Awaited<ReturnType<typeof mountScoped>>) {
  await w.findAll('[data-testid="kanri-media-card"]')[0]!.trigger('click')
  await flushPromises()
}

/** The open details tab outlives the component, so tests that need the fields open Description. */
async function openDescription(w: Awaited<ReturnType<typeof mountScoped>>) {
  await w.findAll('[role="tab"]').find(t => t.text() === 'Description')!.trigger('click')
  await flushPromises()
}

async function openFile(w: Awaited<ReturnType<typeof mountScoped>>) {
  await w.findAll('[role="tab"]').find(t => t.text() === 'File')!.trigger('click')
  await flushPromises()
}

describe('MediaPanel', () => {
  it('fetches the scoped space media on mount', async () => {
    mount(MediaPanel, { props: { scope: space('alpha') }, global: { stubs } })
    await flushPromises()
    expect(listSpaceMedia).toHaveBeenCalledWith('alpha')
  })

  it('card_click_selects_and_shows_details', async () => {
    const w = await mountScoped(true)
    expect(w.findComponent(MediaFileDetails).exists()).toBe(false)
    await selectFirstCard(w)
    const details = w.getComponent(MediaFileDetails)
    expect(details.props('file')).toMatchObject({ filename: 'gallery/photo.jpg', content_type: 'image/jpeg', is_private: false })
    expect(w.findAll('[data-testid="kanri-media-card"]')[0]!.attributes('aria-pressed')).toBe('true')
    expect(w.findAll('[data-testid="kanri-media-card"]')[0]!.classes()).toContain('selected')
    expect(w.findAll('[data-testid="kanri-media-card"]')[1]!.classes()).not.toContain('selected')
  })

  it('a second click on the selected card clears the selection', async () => {
    const w = await mountScoped(true)
    await selectFirstCard(w)
    await selectFirstCard(w)
    expect(w.findComponent(MediaFileDetails).exists()).toBe(false)
  })

  it('details_read_only_for_readers', async () => {
    const w = await mountScoped(false)
    await selectFirstCard(w)
    await openDescription(w)
    expect(w.get('[data-testid="media-alt-text"]').attributes('disabled')).toBeDefined()
  })

  it('details_editable_for_writers', async () => {
    const w = await mountScoped(true)
    await selectFirstCard(w)
    await openDescription(w)
    expect(w.get('[data-testid="media-alt-text"]').attributes('disabled')).toBeUndefined()
  })

  it('house_view_keeps_links', async () => {
    vi.mocked(listMedia).mockResolvedValue([{ name: 'photo.jpg', size: 2048, url: '/media/photo.jpg' }] as never)
    const w = mount(MediaPanel, { props: { scope: null }, global: { stubs } })
    await flushPromises()
    const card = w.get('[data-testid="kanri-media-card"]')
    expect(card.element.tagName).toBe('A')
    expect(card.attributes('href')).toBe('/media/photo.jpg')
    expect(card.attributes('target')).toBe('_blank')
    await card.trigger('click')
    expect(w.findComponent(MediaFileDetails).exists()).toBe(false)
  })

  it('visibility_toggle_updates_the_card', async () => {
    vi.mocked(setMediaVisibility).mockResolvedValue({ is_private: true })
    const w = await mountScoped(true)
    await selectFirstCard(w)
    expect(w.findAll('[data-testid="kanri-media-card"]')[0]!.text()).not.toContain('private')
    w.getComponent(MediaFileDetails).vm.$emit('toggleVisibility')
    await flushPromises()
    expect(setMediaVisibility).toHaveBeenCalledWith('gallery/photo.jpg', true)
    expect(w.findAll('[data-testid="kanri-media-card"]')[0]!.text()).toContain('private')
    expect(w.getComponent(MediaFileDetails).props('file')).toMatchObject({ is_private: true })
  })

  it('readers_see_visibility_as_text', async () => {
    const w = await mountScoped(false)
    await selectFirstCard(w)
    await openFile(w)
    expect(w.find('[data-testid="media-toggle-private-gallery/photo.jpg"]').exists()).toBe(false)
    expect(w.get('[data-testid="media-visibility"]').text()).toBe('Public')
    await w.findAll('[data-testid="kanri-media-card"]')[1]!.trigger('click')
    await flushPromises()
    expect(w.get('[data-testid="media-visibility"]').text()).toBe('Private')
    expect(setMediaVisibility).not.toHaveBeenCalled()
  })

  it('writers_get_a_visibility_button', async () => {
    const w = await mountScoped(true)
    await selectFirstCard(w)
    await openFile(w)
    expect(w.find('[data-testid="media-toggle-private-gallery/photo.jpg"]').exists()).toBe(true)
    expect(w.find('[data-testid="media-visibility"]').exists()).toBe(false)
  })

  it('visibility_error_clears_on_the_next_change', async () => {
    vi.mocked(setMediaVisibility)
      .mockRejectedValueOnce(new Error(''))
      .mockRejectedValueOnce(new Error(''))
      .mockImplementationOnce(() => new Promise(() => {}))
    const w = await mountScoped(true)
    await selectFirstCard(w)
    const banners = () => w.findAllComponents({ name: 'ErrorBanner' })
    w.getComponent(MediaFileDetails).vm.$emit('toggleVisibility')
    await flushPromises()
    expect(banners().map(b => b.props('message'))).toEqual(['Visibility not changed. Try again.'])
    // The banner can be dismissed.
    banners()[0]!.vm.$emit('dismiss')
    await flushPromises()
    expect(banners()).toHaveLength(0)

    w.getComponent(MediaFileDetails).vm.$emit('toggleVisibility')
    await flushPromises()
    expect(banners()).toHaveLength(1)
    w.getComponent(MediaFileDetails).vm.$emit('toggleVisibility')
    await flushPromises()
    expect(banners()).toHaveLength(0)
  })
})
