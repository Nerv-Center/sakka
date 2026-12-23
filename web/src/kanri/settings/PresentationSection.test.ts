import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { SpaceInfo } from '@/api/types'
import { getSpaceScopedSettings, listRemixesForFile, patchSpaceSettings } from '@/api/client'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import PresentationSection from './PresentationSection.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
vi.mock('@/api/client', () => ({
  getSpaceScopedSettings: vi.fn(), patchSpaceSettings: vi.fn(), patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(),
  listRemixesForFile: vi.fn(async () => []), triggerBuild: vi.fn(async () => ({})), lastRestartRequired: { value: [] },
}))

const SPACE = { slug: 'docs', name: 'Docs', space_type: 'blog', visibility: 'public' } as SpaceInfo
const VALUES = { cover: 'poster.jpg', cover_remix_id: null, cover_video: null, card_label: 'Chapter', accent_color: '#21bc6b', card_source: 'og', card_animation: 'drift' }

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getSpaceScopedSettings).mockResolvedValue({ values: VALUES })
  vi.mocked(patchSpaceSettings).mockResolvedValue({ values: VALUES, restart_required: [] })
})

async function mountSection() {
  const wrapper = mount(PresentationSection, {
    props: { space: SPACE, canCustomize: true },
    global: { stubs: {
      RouterLink: { props: ['to'], template: '<a :href="to"><slot /></a>' },
      MediaPickerModal: true,
      ColorSeedInput: { props: ['modelValue'], emits: ['update:modelValue', 'change'], template: '<input class="accent-stub" :value="modelValue" @input="$emit(\'update:modelValue\', $event.target.value)" @change="$emit(\'change\', $event.target.value)">' },
    } },
  })
  await flushPromises()
  return wrapper
}

describe('PresentationSection', () => {
  it('commits card label as one scoped key', async () => {
    const wrapper = await mountSection()
    const input = wrapper.get('[data-setting-id="card_label"] input')
    await input.setValue('Chapter 2')
    await input.trigger('keydown', { key: 'Enter' })
    await flushPromises()
    expect(patchSpaceSettings).toHaveBeenCalledWith('docs', { card_label: 'Chapter 2' })
  })

  it('clears the optional card label to null', async () => {
    const wrapper = await mountSection()
    const input = wrapper.get('[data-setting-id="card_label"] input')
    await input.setValue('')
    await input.trigger('keydown', { key: 'Enter' })
    await flushPromises()
    expect(patchSpaceSettings).toHaveBeenCalledWith('docs', { card_label: null })
  })

  it('keeps animation and video rows visible with dependency reasons', async () => {
    const wrapper = await mountSection()
    const animation = wrapper.get('[data-setting-id="card_animation"]')
    const video = wrapper.get('[data-setting-id="cover_video"]')
    expect(animation.text()).toContain('Choose Animation as the card source.')
    expect(video.text()).toContain('Choose Video as the card source.')
    expect(animation.get('button.fx-tile').attributes('disabled')).toBeDefined()
    expect(video.get('[data-action="choose-video"]').attributes('disabled')).toBeDefined()
  })

  it('reacts to a successful source commit and enables the matching control', async () => {
    const wrapper = await mountSection()
    await wrapper.get('[data-testid="presentation-card-source"]').setValue('animation')
    await flushPromises()
    expect(patchSpaceSettings).toHaveBeenCalledWith('docs', { card_source: 'animation' })
    expect(wrapper.get('[data-setting-id="card_animation"] button.fx-tile').attributes('disabled')).toBeUndefined()
    expect(wrapper.get('[data-setting-id="cover_video"] [data-action="choose-video"]').attributes('disabled')).toBeDefined()
  })

  it('rolls the atomic source control back when persistence fails', async () => {
    vi.mocked(patchSpaceSettings).mockRejectedValueOnce(new Error('offline'))
    const wrapper = await mountSection()
    const source = wrapper.get('[data-testid="presentation-card-source"]')
    await source.setValue('animation')
    await flushPromises()
    expect((source.element as HTMLSelectElement).value).toBe('og')
    expect(wrapper.get('[data-setting-id="card_source"]').text()).toContain('offline')
  })

  it('reloads when the selected space changes', async () => {
    const wrapper = await mountSection()
    vi.mocked(getSpaceScopedSettings).mockResolvedValueOnce({ values: { ...VALUES, card_label: 'Beta' } })
    await wrapper.setProps({ space: { ...SPACE, slug: 'beta', name: 'Beta' } })
    await flushPromises()
    expect(getSpaceScopedSettings).toHaveBeenLastCalledWith('beta')
    expect((wrapper.get('[data-setting-id="card_label"] input').element as HTMLInputElement).value).toBe('Beta')
  })

  it('clears the coupled remix id in the same patch when the cover is removed', async () => {
    vi.mocked(getSpaceScopedSettings).mockResolvedValue({ values: { ...VALUES, cover_remix_id: 7 } })
    const wrapper = await mountSection()
    await wrapper.get('[data-setting-id="cover"] .link-danger').trigger('click')
    await flushPromises()

    expect(patchSpaceSettings).toHaveBeenCalledTimes(1)
    expect(patchSpaceSettings).toHaveBeenCalledWith('docs', { cover: null, cover_remix_id: null })
    expect((wrapper.get('[data-setting-id="cover_remix_id"] select').element as HTMLSelectElement).value).toBe('')
  })

  it('replaces stale remix error state after a successful coupled cover clear', async () => {
    vi.mocked(getSpaceScopedSettings).mockResolvedValue({ values: { ...VALUES, cover_remix_id: 7 } })
    vi.mocked(listRemixesForFile).mockResolvedValue([{ id: 7, label: 'Poster remix' }] as never)
    vi.mocked(patchSpaceSettings)
      .mockRejectedValueOnce(new Error('remix offline'))
      .mockResolvedValueOnce({ values: { ...VALUES, cover: null, cover_remix_id: null }, restart_required: [] })
    const wrapper = await mountSection()
    await flushPromises()
    await wrapper.get('[data-setting-id="cover_remix_id"] select').setValue('')
    await flushPromises()
    expect(wrapper.get('[data-setting-id="cover_remix_id"]').text()).toContain('remix offline')

    await wrapper.get('[data-setting-id="cover"] .link-danger').trigger('click')
    await flushPromises()
    expect(wrapper.get('[data-setting-id="cover_remix_id"]').text()).not.toContain('remix offline')
    expect((wrapper.get('[data-setting-id="cover_remix_id"] select').element as HTMLSelectElement).value).toBe('')
  })

  it('clears the coupled remix id in the same patch when the cover is replaced', async () => {
    vi.mocked(getSpaceScopedSettings).mockResolvedValue({ values: { ...VALUES, cover_remix_id: 7 } })
    const wrapper = await mountSection()
    await wrapper.get('[data-action="choose-cover"]').trigger('click')
    wrapper.findComponent({ name: 'MediaPickerModal' }).vm.$emit('select', '/media/replacement.jpg')
    await flushPromises()

    expect(patchSpaceSettings).toHaveBeenCalledTimes(1)
    expect(patchSpaceSettings).toHaveBeenCalledWith('docs', { cover: 'replacement.jpg', cover_remix_id: null })
    expect((wrapper.get('[data-setting-id="cover_remix_id"] select').element as HTMLSelectElement).value).toBe('')
  })

  it('keeps the folder of a cover from the space\'s own files', async () => {
    const wrapper = await mountSection()
    await wrapper.get('[data-action="choose-cover"]').trigger('click')
    wrapper.findComponent({ name: 'MediaPickerModal' }).vm.$emit('select', '/media/docs/header.jpg')
    await flushPromises()
    expect(vi.mocked(patchSpaceSettings).mock.calls.at(-1)).toEqual(['docs', expect.objectContaining({ cover: 'docs/header.jpg' })])
  })

  it('keeps remix options for the newest cover when an older lookup resolves last', async () => {
    let resolvePoster!: (value: { id: number; label: string }[]) => void
    let resolveBeta!: (value: { id: number; label: string }[]) => void
    vi.mocked(listRemixesForFile).mockImplementation(file => new Promise(resolve => {
      if (file === 'poster.jpg') resolvePoster = resolve
      else resolveBeta = resolve
    }) as never)
    const wrapper = await mountSection()
    vi.mocked(getSpaceScopedSettings).mockResolvedValueOnce({ values: { ...VALUES, cover: 'beta.jpg' } })
    await wrapper.setProps({ space: { ...SPACE, slug: 'beta', name: 'Beta' } })
    await flushPromises()

    resolveBeta([{ id: 2, label: 'Beta remix' }])
    await flushPromises()
    resolvePoster([{ id: 1, label: 'Poster remix' }])
    await flushPromises()

    const text = wrapper.get('[data-setting-id="cover_remix_id"]').text()
    expect(text).toContain('Beta remix')
    expect(text).not.toContain('Poster remix')
  })

  it('previews accent changes and commits only the final gesture value', async () => {
    const wrapper = await mountSection()
    const accent = wrapper.get('.accent-stub')
    ;(accent.element as HTMLInputElement).value = '#112233'
    await accent.trigger('input')
    ;(accent.element as HTMLInputElement).value = '#445566'
    await accent.trigger('input')
    expect(patchSpaceSettings).not.toHaveBeenCalled()

    await accent.trigger('change')
    await flushPromises()
    expect(patchSpaceSettings).toHaveBeenCalledTimes(1)
    expect(patchSpaceSettings).toHaveBeenCalledWith('docs', { accent_color: '#445566' })
  })

  it('associates composite focus targets with their row descriptions', async () => {
    const wrapper = await mountSection()
    const cover = wrapper.get('[data-setting-id="cover"]')
    const chooseCover = cover.get('[data-action="choose-cover"]')
    expect(chooseCover.attributes('aria-describedby')).toBe(cover.get('[data-description]').attributes('id'))

    const animation = wrapper.get('[data-setting-id="card_animation"]')
    expect(animation.get('button.fx-tile').attributes('aria-describedby')).toBe(animation.get('[data-description]').attributes('id'))
  })
})

describe('accent color typed as text', () => {
  // clearAllMocks keeps queued once-results, so one test's unused rejection
  // would answer the next test's request.
  beforeEach(() => {
    vi.mocked(patchSpaceSettings).mockReset()
    vi.mocked(patchSpaceSettings).mockResolvedValue({ values: VALUES, restart_required: [] })
  })

  async function mountWithColorInput() {
    const wrapper = mount(PresentationSection, {
      props: { space: SPACE, canCustomize: true },
      global: { stubs: { RouterLink: true, MediaPickerModal: true, ChromePicker: true } },
    })
    await flushPromises()
    const row = wrapper.get('[data-setting-id="accent_color"]')
    return { row, text: row.get('input[type="text"]') }
  }

  it('keeps an accent the server refuses and shows its message', async () => {
    vi.mocked(patchSpaceSettings).mockRejectedValueOnce(
      Object.assign(new Error("'accent_color': Accent color must be a hex color like #21bc6b"), { status: 400 }))
    const { row, text } = await mountWithColorInput()
    await text.setValue('bluish')
    await text.trigger('blur')
    await flushPromises()

    expect(patchSpaceSettings).toHaveBeenCalledWith('docs', { accent_color: 'bluish' })
    expect((text.element as HTMLInputElement).value).toBe('bluish')
    expect(row.get('[data-description]').text()).toContain('Not saved: Accent color must be a hex color like #21bc6b')
  })

  it('still saves a hex color typed into the field', async () => {
    const { row, text } = await mountWithColorInput()
    await text.setValue('#123456')
    await text.trigger('blur')
    await flushPromises()

    expect(patchSpaceSettings).toHaveBeenCalledWith('docs', { accent_color: '#123456' })
    expect((text.element as HTMLInputElement).value).toBe('#123456')
    expect(row.text()).not.toContain('Not saved')
  })
})

it('keeps cover and card values visible but prevents picker and reset writes when locked', async () => {
  const wrapper = await mountSection()
  await wrapper.setProps({ canCustomize: false })
  for (const control of wrapper.findAll('button, input, select')) {
    expect(control.attributes('disabled')).toBeDefined()
  }
  expect(wrapper.find('[data-action="choose-cover"]').exists()).toBe(true)
})

it('only offers the instance remix editor to instance admins with editing enabled', async () => {
  const wrapper = await mountSection()
  expect(wrapper.find('a[href^="/admin/media/remix/"]').exists()).toBe(false)
  await wrapper.setProps({ canEditMedia: true })
  expect(wrapper.find('a[href^="/admin/media/remix/"]').exists()).toBe(true)
  await wrapper.setProps({ canCustomize: false })
  expect(wrapper.find('a[href^="/admin/media/remix/"]').exists()).toBe(false)
})

it.each(['choose-cover', 'choose-video'])('stores an upload from the %s picker in the space', async (action) => {
  vi.mocked(getSpaceScopedSettings).mockResolvedValue({ values: { ...VALUES, card_source: 'video' } })
  const wrapper = await mountSection()
  await wrapper.get(`[data-action="${action}"]`).trigger('click')
  expect(wrapper.getComponent(MediaPickerModal).props('uploadSpace')).toBe('docs')
})
