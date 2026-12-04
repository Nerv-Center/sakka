import { beforeEach, describe, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type DOMWrapper } from '@vue/test-utils'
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
  it('names the page and its cards in the active locale', async () => {
    const { shell, settings: kanriSettings } = en.kanri
    const xx = { ...en, kanri: {
      ...en.kanri,
      shell: { ...shell, nav: { ...shell.nav, views: { ...shell.nav.views,
        identityAppearance: 'xx Identity & appearance', accessPublishing: 'xx Access & publishing' } } },
      settings: { ...kanriSettings, settingsSurface: { ...kanriSettings.settingsSurface,
        cards: { identity: 'xx Identity', appearance: 'xx Appearance', access: 'xx Access', publishing: 'xx Publishing' } } },
    } }
    const plugins = config.global.plugins
    config.global.plugins = [createI18n({ legacy: false, locale: 'xx', messages: { en, xx } })]
    try {
      const customize = await mountSurface(SPACE, 'customize')
      expect(customize.get('.ss-title').text()).toBe('xx Identity & appearance')
      expect(customize.findAll('.ss-section h2').map(title => title.text())).toEqual(['xx Identity', 'xx Appearance'])
      const settings = await mountSurface(SPACE, 'settings')
      expect(settings.get('.ss-title').text()).toBe('xx Access & publishing')
      expect(settings.findAll('.ss-section h2').map(title => title.text())).toEqual(['xx Access', 'xx Publishing'])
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
