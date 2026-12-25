import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, enableAutoUnmount, flushPromises, mount, type DOMWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { SpaceInfo } from '@/api/types'
import { getSettings, getSpaceScopedSettings, patchSpaceSettings } from '@/api/client'
import SettingsSurface from './SettingsSurface.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  getSettings: vi.fn(), getSpaceScopedSettings: vi.fn(), patchSpaceSettings: vi.fn(),
  patchInstanceSettings: vi.fn(), patchUserSettings: vi.fn(), triggerBuild: vi.fn(async () => ({})),
  lastRestartRequired: { value: [] },
}))

enableAutoUnmount(afterEach)

const SPACE = {
  slug: 'tech', name: 'Tech', description: null, theme: null, space_type: 'blog',
  layout: null, cover: null, cover_remix_id: null, visibility: 'public',
  default_visibility: null, default_license: null, backend_name: null, git_remote: null,
} as SpaceInfo
const VALUES = { name: 'Tech', description: 'Notes', visibility: 'public', theme: null, default_visibility: null, default_license: 'cc-by' }

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getSettings).mockResolvedValue({
    config: { default_theme: 'dusk', default_visibility: 'public', default_license: 'cc0' },
    themes: ['dusk', 'terminal'], runtime_settings: {},
  } as never)
  vi.mocked(getSpaceScopedSettings).mockResolvedValue({ values: VALUES })
  vi.mocked(patchSpaceSettings).mockResolvedValue({ values: VALUES, restart_required: [] })
})

async function mountSurface(space = SPACE, area: 'settings' | 'customize' = 'customize') {
  const wrapper = mount(SettingsSurface, { props: { scope: space, area, canCustomize: true } })
  await flushPromises()
  return wrapper
}

/** Choose Override on the inherited theme row, then pick `theme` from its select. */
async function overrideTheme(row: Omit<DOMWrapper<Element>, 'exists'>, theme: string) {
  await row.get('[data-action="override"]').trigger('click')
  await row.get('button.select-trigger').trigger('click')
  await row.findAll('[role="option"]').find(option => option.text() === theme)!.trigger('click')
  await flushPromises()
}

describe('SettingsSurface', () => {
  it('names its cards in the active locale and leaves the page title to the page header', async () => {
    const { settings: kanriSettings } = en.kanri
    const xx = { ...en, kanri: {
      ...en.kanri,
      settings: { ...kanriSettings, settingsSurface: { ...kanriSettings.settingsSurface,
        cards: { identity: 'xx Identity', appearance: 'xx Appearance', access: 'xx Access', publishing: 'xx Publishing' } } },
    } }
    const plugins = config.global.plugins
    config.global.plugins = [createI18n({ legacy: false, locale: 'xx', messages: { en, xx } })]
    try {
      const customize = await mountSurface(SPACE, 'customize')
      expect(customize.findAll('h1, h2').map(title => title.text())).toEqual(['xx Identity', 'xx Appearance'])
      const settings = await mountSurface(SPACE, 'settings')
      expect(settings.findAll('h1, h2').map(title => title.text())).toEqual(['xx Access', 'xx Publishing'])
    } finally {
      config.global.plugins = plugins
    }
  })

  it('shows inherited values from public instance settings and persists override then reset', async () => {
    const wrapper = await mountSurface()
    const row = wrapper.get('[data-setting-id="theme"]')
    expect(row.text()).toContain('Theme')
    expect(row.text()).toContain('Inherited')
    expect(row.text()).toContain('dusk')
    await overrideTheme(row, 'terminal')
    expect(patchSpaceSettings).toHaveBeenCalledWith('tech', { theme: 'terminal' })
    expect(row.text()).toContain('Overridden')
    await row.get('[data-action="reset"]').trigger('click')
    await flushPromises()
    expect(patchSpaceSettings).toHaveBeenLastCalledWith('tech', { theme: null })
    expect(row.text()).toContain('Inherited')
  })

  it('Override offers the inherited theme and saves only the theme picked next', async () => {
    const wrapper = await mountSurface()
    const row = wrapper.get('[data-setting-id="theme"]')
    await row.get('[data-action="override"]').trigger('click')
    await flushPromises()
    expect(patchSpaceSettings).not.toHaveBeenCalled()
    const trigger = row.get('button.select-trigger')
    expect(trigger.attributes('disabled')).toBeUndefined()
    expect(trigger.text()).toBe('dusk')

    await trigger.trigger('click')
    await row.findAll('[role="option"]').find(option => option.text() === 'terminal')!.trigger('click')
    await flushPromises()
    expect(patchSpaceSettings).toHaveBeenCalledOnce()
    expect(patchSpaceSettings).toHaveBeenCalledWith('tech', { theme: 'terminal' })
    expect(row.text()).toContain('Overridden')
    expect(row.get('button.select-trigger').text()).toBe('terminal')
  })

  it('commits identity text as a one-key patch', async () => {
    const wrapper = await mountSurface()
    const input = wrapper.get('[data-setting-id="name"] input')
    await input.setValue('Engineering')
    await input.trigger('keydown', { key: 'Enter' })
    await flushPromises()
    expect(patchSpaceSettings).toHaveBeenCalledWith('tech', { name: 'Engineering' })
  })

  it('clears the optional description to null', async () => {
    const wrapper = await mountSurface()
    const input = wrapper.get('[data-setting-id="description"] textarea')
    await input.setValue('')
    await input.trigger('blur')
    await flushPromises()
    expect(patchSpaceSettings).toHaveBeenCalledWith('tech', { description: null })
  })

  it('rolls an atomic reset back to the persisted override after failure', async () => {
    vi.mocked(getSpaceScopedSettings).mockResolvedValue({ values: { ...VALUES, theme: 'terminal' } })
    vi.mocked(patchSpaceSettings).mockRejectedValueOnce(new Error('offline'))
    const wrapper = await mountSurface()
    const row = wrapper.get('[data-setting-id="theme"]')
    await row.get('[data-action="reset"]').trigger('click')
    await flushPromises()
    expect(row.text()).toContain('Overridden')
    expect(row.text()).toContain('offline')
  })

  it('reloads scoped values when the space changes', async () => {
    const wrapper = await mountSurface()
    vi.mocked(getSpaceScopedSettings).mockResolvedValueOnce({ values: { ...VALUES, name: 'Design' } })
    await wrapper.setProps({ scope: { ...SPACE, slug: 'design', name: 'Design' } })
    await flushPromises()
    expect(getSpaceScopedSettings).toHaveBeenLastCalledWith('design')
    expect((wrapper.get('[data-setting-id="name"] input').element as HTMLInputElement).value).toBe('Design')
  })

  it('remounts rows on a slug change so dirty and failed state cannot cross scopes', async () => {
    const wrapper = await mountSurface()
    const oldInput = wrapper.get('[data-setting-id="name"] input')
    await oldInput.setValue('Uncommitted Tech Draft')

    vi.mocked(patchSpaceSettings).mockRejectedValueOnce(new Error('tech offline'))
    await overrideTheme(wrapper.get('[data-setting-id="theme"]'), 'terminal')
    expect(wrapper.get('[data-setting-id="theme"]').text()).toContain('tech offline')

    vi.mocked(getSpaceScopedSettings).mockResolvedValueOnce({ values: { ...VALUES, name: 'Design', visibility: 'unlisted' } })
    await wrapper.setProps({ scope: { ...SPACE, slug: 'design', name: 'Design' } })
    await flushPromises()

    expect((wrapper.get('[data-setting-id="name"] input').element as HTMLInputElement).value).toBe('Design')
    expect(wrapper.text()).not.toContain('tech offline')
    await wrapper.get('[data-setting-id="name"] input').setValue('Design Team')
    await wrapper.get('[data-setting-id="name"] input').trigger('keydown', { key: 'Enter' })
    await flushPromises()
    expect(patchSpaceSettings).toHaveBeenLastCalledWith('design', { name: 'Design Team' })
  })

  it('does not let an old pending commit overwrite rows mounted for a new slug', async () => {
    let resolveOld!: (value: { values: typeof VALUES; restart_required: string[] }) => void
    vi.mocked(patchSpaceSettings).mockImplementationOnce(() => new Promise(resolve => { resolveOld = resolve }))
    const wrapper = await mountSurface()
    const oldInput = wrapper.get('[data-setting-id="name"] input')
    await oldInput.setValue('Saved Tech')
    await oldInput.trigger('keydown', { key: 'Enter' })

    vi.mocked(getSpaceScopedSettings).mockResolvedValueOnce({ values: { ...VALUES, name: 'Design' } })
    await wrapper.setProps({ scope: { ...SPACE, slug: 'design', name: 'Design' } })
    await flushPromises()
    resolveOld({ values: VALUES, restart_required: [] })
    await flushPromises()

    expect((wrapper.get('[data-setting-id="name"] input').element as HTMLInputElement).value).toBe('Design')
    await wrapper.get('[data-setting-id="name"] input').setValue('Design Saved')
    await wrapper.get('[data-setting-id="name"] input').trigger('keydown', { key: 'Enter' })
    await flushPromises()
    expect(patchSpaceSettings).toHaveBeenLastCalledWith('design', { name: 'Design Saved' })
  })

  it('names the site theme and no license when the instance sets neither', async () => {
    vi.mocked(getSettings).mockResolvedValue({
      config: { default_theme: null, default_visibility: 'public', default_license: null },
      themes: ['dusk', 'terminal', 'vanilla-base'], runtime_settings: {},
    } as never)
    vi.mocked(getSpaceScopedSettings).mockResolvedValue({ values: { ...VALUES, default_license: null } })
    const customize = await mountSurface()
    const theme = customize.get('[data-setting-id="theme"]')
    expect(theme.get('[data-description]').text()).toContain('Instance default (vanilla-base)')
    expect(theme.get('button.select-trigger').text()).toBe('vanilla-base')
    await theme.get('[data-action="override"]').trigger('click')
    await flushPromises()
    expect(patchSpaceSettings).not.toHaveBeenCalled()
    expect(theme.get('button.select-trigger').attributes('disabled')).toBeUndefined()
    expect(theme.get('button.select-trigger').text()).toBe('vanilla-base')

    const settings = await mountSurface(SPACE, 'settings')
    expect(settings.get('[data-setting-id="default_license"] [data-description]').text()).toContain('Instance default (None)')
  })

  it('forwards inherited license row status to the focusable picker control', async () => {
    const wrapper = await mountSurface(SPACE, 'settings')
    const row = wrapper.get('[data-setting-id="default_license"]')
    const picker = row.get('button.select-trigger')
    expect(picker.attributes('aria-describedby')).toBe(row.get('[data-description]').attributes('id'))
  })
})

describe('space area boundaries', () => {
  it('shows only presentation fields in Customize and access/defaults in Settings', async () => {
    const customize = await mountSurface()
    expect(customize.find('[data-setting-id="name"]').exists()).toBe(true)
    expect(customize.find('[data-setting-id="visibility"]').exists()).toBe(false)
    expect(customize.find('[data-setting-id="default_license"]').exists()).toBe(false)
    const settings = await mountSurface(SPACE, 'settings')
    expect(settings.find('[data-setting-id="name"]').exists()).toBe(false)
    expect(settings.find('[data-setting-id="theme"]').exists()).toBe(false)
    expect(settings.find('[data-setting-id="visibility"]').exists()).toBe(true)
  })
  it('disables identity and theme reset while leaving publishing defaults usable', async () => {
    const wrapper = await mountSurface()
    await wrapper.setProps({ canCustomize: false })
    expect(wrapper.get('[data-setting-id="name"] input').attributes('disabled')).toBeDefined()
    expect(wrapper.find('[data-action="override"]').exists()).toBe(false)
    const settings = await mountSurface(SPACE, 'settings')
    await settings.setProps({ canCustomize: false })
    expect(settings.get('[data-setting-id="visibility"] [role="radio"]').attributes('disabled')).toBeUndefined()
  })
  it('emits permission-denied while keeping a rejected text draft', async () => {
    vi.mocked(patchSpaceSettings).mockRejectedValueOnce(Object.assign(new Error('Customization is restricted'), { status: 403 }))
    const wrapper = await mountSurface()
    await wrapper.get('[data-setting-id="name"] input').setValue('My draft')
    await wrapper.get('[data-setting-id="name"] input').trigger('blur')
    await flushPromises()
    expect(wrapper.emitted('permission-denied')).toHaveLength(1)
    expect((wrapper.get('[data-setting-id="name"] input').element as HTMLInputElement).value).toBe('My draft')
    expect(wrapper.get('[data-setting-id="name"]').text()).toContain('Customization is restricted')
  })
})

describe('SettingsSurface, making a space private', () => {
  const REFUSED = 'Nobody can upload files here until an administrator adds local storage.'
  const LOCAL = 'New files will go to local storage.'

  function willChange(leaves_s3: boolean, private_uploads_refused: boolean, s3_files: number) {
    vi.mocked(getSpaceScopedSettings).mockResolvedValueOnce({
      values: VALUES,
      private_change: { leaves_s3, private_uploads_refused, s3_files },
    })
  }

  async function pickPrivate() {
    const wrapper = await mountSurface(SPACE, 'settings')
    const row = wrapper.get('[data-setting-id="visibility"]')
    const option = (name: string) => row.findAll('[role="radio"]').find(radio => radio.text() === name)!
    const picked = () => row.findAll('[role="radio"]').find(radio => radio.attributes('aria-checked') === 'true')!.text()
    return { wrapper, row, option, picked, pick: async () => {
      await option('Private').trigger('click')
      await flushPromises()
    } }
  }

  const inBody = <T extends Element>(selector: string) => document.body.querySelector<T>(selector)
  const dialog = () => inBody('dialog')
  const lines = () => [...dialog()!.querySelectorAll('p')].map(line => line.textContent!.trim())
  async function click(testid: 'confirm-modal-confirm' | 'confirm-modal-cancel') {
    inBody<HTMLButtonElement>(`[data-testid="${testid}"]`)!.click()
    await flushPromises()
  }

  it.each([
    [true, false, 1284, [LOCAL, '1,284 files already in this space can still be opened by anyone with the link.']],
    [true, false, 1, [LOCAL, '1 file already in this space can still be opened by anyone with the link.']],
    [true, false, 0, [LOCAL]],
    [true, true, 0, [REFUSED]],
    [true, true, 2, [REFUSED, '2 files already in this space can still be opened by anyone with the link.']],
    [false, false, 2, ['2 files already in this space can still be opened by anyone with the link.']],
  ])('asks first: leaves S3 %s, refused %s, %i files', async (leaves, refused, files, expected) => {
    const { pick } = await pickPrivate()
    willChange(leaves, refused, files)
    await pick()
    expect(dialog()!.textContent).toContain('Make this space private?')
    expect(lines()).toEqual(expected)
    const confirm = inBody('[data-testid="confirm-modal-confirm"]')!
    expect(confirm.textContent!.trim()).toBe('Make private')
    expect(confirm.className).toContain('btn-primary')
    expect(inBody('[data-testid="confirm-modal-cancel"]')!.textContent!.trim()).toBe('Cancel')
    expect(patchSpaceSettings).not.toHaveBeenCalled()
  })

  it('saves the visibility after the confirmation', async () => {
    const { pick, picked } = await pickPrivate()
    willChange(true, false, 0)
    await pick()
    await click('confirm-modal-confirm')
    expect(patchSpaceSettings).toHaveBeenCalledOnce()
    expect(patchSpaceSettings).toHaveBeenCalledWith('tech', { visibility: 'private' })
    expect(picked()).toBe('Private')
    expect(dialog()).toBeNull()
  })

  it('keeps the old visibility after Cancel', async () => {
    const { pick, picked } = await pickPrivate()
    willChange(true, false, 3)
    await pick()
    await click('confirm-modal-cancel')
    expect(patchSpaceSettings).not.toHaveBeenCalled()
    expect(picked()).toBe('Public')
    expect(dialog()).toBeNull()
  })

  it('saves at once when nothing of the space is on S3', async () => {
    const { pick, picked } = await pickPrivate()
    willChange(false, false, 0)
    await pick()
    expect(dialog()).toBeNull()
    expect(patchSpaceSettings).toHaveBeenCalledWith('tech', { visibility: 'private' })
    expect(picked()).toBe('Private')
  })

  it('saves another visibility without reading what private would change', async () => {
    const { option } = await pickPrivate()
    await option('Unlisted').trigger('click')
    await flushPromises()
    expect(getSpaceScopedSettings).toHaveBeenCalledOnce()
    expect(patchSpaceSettings).toHaveBeenCalledWith('tech', { visibility: 'unlisted' })
  })

  it('shows the error of a failed read, saves nothing, and reads again on Retry', async () => {
    const { pick, picked, row } = await pickPrivate()
    vi.mocked(getSpaceScopedSettings).mockRejectedValueOnce(new Error('settings are unreadable'))
    await pick()
    expect(row.text()).toContain('settings are unreadable')
    expect(picked()).toBe('Public')
    expect(dialog()).toBeNull()

    willChange(true, false, 0)
    await row.get('[data-action="retry"]').trigger('click')
    await flushPromises()
    expect(dialog()).not.toBeNull()
    expect(patchSpaceSettings).not.toHaveBeenCalled()
  })
})

describe('SettingsSurface, an answer without what private would change', () => {
  it('counts as a failed read and saves nothing', async () => {
    const wrapper = await mountSurface(SPACE, 'settings')
    const row = wrapper.get('[data-setting-id="visibility"]')
    await row.findAll('[role="radio"]').find(radio => radio.text() === 'Private')!.trigger('click')
    await flushPromises()
    expect(row.text()).toContain('Could not load settings. Reload the page to try again.')
    expect(patchSpaceSettings).not.toHaveBeenCalled()
  })
})
