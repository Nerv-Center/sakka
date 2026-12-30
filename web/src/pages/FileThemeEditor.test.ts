import { afterEach, describe, it, expect, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { computed, defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import * as client from '@/api/client'
import type { FontFamily } from '@/api/types'
import en from '@/i18n/locales/en.json'
import FileThemeEditor, { isBgOverridden } from './FileThemeEditor.vue'
import FontManager from '@/components/theme/FontManager.vue'
import PublishState from '@/components/ui/PublishState.vue'
import { DEFAULT_BACKDROP, type BackdropConfig } from '@/composables/useThemePageScope'

// Every API call is a mock that resolves to an empty object unless the test says otherwise.
vi.mock('@/api/client', async importOriginal => {
  const actual = await importOriginal<Record<string, unknown>>()
  return Object.fromEntries(Object.entries(actual).map(([name, value]) => [name, typeof value === 'function' ? vi.fn().mockResolvedValue({}) : value]))
})
// Keeps what the editor sends to the preview, so a test can read it.
const patchPreview = vi.hoisted(() => vi.fn())
vi.mock('@/composables/previewBridge', async importOriginal => ({
  ...await importOriginal<typeof import('@/composables/previewBridge')>(),
  patchPreview,
}))
const api = {
  getThemeFile: vi.mocked(client.getThemeFile),
  updateThemeFile: vi.mocked(client.updateThemeFile),
  triggerBuild: vi.mocked(client.triggerBuild),
}
const navigation = vi.hoisted(() => ({ leave: undefined as undefined | (() => boolean | Promise<boolean>) }))
vi.mock('vue-router', () => ({
  useRoute: () => ({ params: { slug: 'my-theme' }, query: {} }),
  onBeforeRouteLeave: (guard: () => boolean | Promise<boolean>) => { navigation.leave = guard },
  onBeforeRouteUpdate: () => {},
}))
// The background override is the one edit the stubbed editor can make; set it before mounting.
const bgDirty = vi.hoisted(() => ({ value: false }))
// Set to make the page scope's own save (background, decoration, card style) fail.
const scopeSaveError = vi.hoisted(() => ({ value: null as Error | null }))
vi.mock('@/composables/useThemePageScope', async importOriginal => {
  const actual = await importOriginal<typeof import('@/composables/useThemePageScope')>()
  return {
    ...actual,
    useThemePageScope: (slug: string) => {
      const scope = actual.useThemePageScope(slug)
      return {
        ...scope,
        isBgDirty: computed(() => bgDirty.value),
        saveForScope: async (...args: Parameters<typeof scope.saveForScope>) => {
          if (scopeSaveError.value) throw scopeSaveError.value
          return scope.saveForScope(...args)
        },
      }
    },
  }
})

// isBgOverridden backs the Background panel's override/inherit banner (and
// what the Clear button resets) for a non-default scope. A scope must read
// as "overridden" whenever EITHER half of the stored blob differs from
// site-wide — the effect, the backdrop, or both — since a backdrop-only
// override never touches bgEffect at all.
describe('isBgOverridden', () => {
  it('is false when the effect is the default and there is no backdrop', () => {
    expect(isBgOverridden('none', null)).toBe(false)
  })

  it('is true for an effect-only override, even with no backdrop', () => {
    expect(isBgOverridden('starfield', null)).toBe(true)
  })

  it('is true for a backdrop-only override (effect none, usable backdrop)', () => {
    const backdrop: BackdropConfig = { ...DEFAULT_BACKDROP, image: '/media/hero.jpg' }
    expect(isBgOverridden('none', backdrop)).toBe(true)
  })

  it('is true for a hidden-but-populated backdrop (a persisted override row, must stay clearable)', () => {
    // A hidden backdrop that still carries media is stored and whole-object-
    // shadows the inherited background, so the banner must show the override +
    // Clear rather than a misleading "inheriting from site-wide".
    const hidden: BackdropConfig = { ...DEFAULT_BACKDROP, image: '/media/hero.jpg', visible: false }
    expect(isBgOverridden('none', hidden)).toBe(true)
  })

  it('is false when a backdrop is stored but carries no media (no image or video)', () => {
    const empty: BackdropConfig = { ...DEFAULT_BACKDROP }
    expect(isBgOverridden('none', empty)).toBe(false)
  })

  it('is true when both the effect and the backdrop are overridden', () => {
    const backdrop: BackdropConfig = { ...DEFAULT_BACKDROP, video: '/media/hero.mp4' }
    expect(isBgOverridden('starfield', backdrop)).toBe(true)
  })
})

// The editor hands a stub UiEditor its props so the test can read what the
// page asks the toolbar to show.
const UiEditorStub = defineComponent({
  name: 'UiEditor',
  components: { PublishState },
  props: { publishes: Boolean, saveStatus: String, isDirty: Boolean, saving: Boolean, partlyLive: Boolean },
  emits: ['save', 'reset', 'refresh-preview'],
  template: `<div data-testid="ui-editor-stub"><PublishState :dirty="isDirty" :failed="saveStatus === 'error'" :partly-live="partlyLive" /><button data-testid="stub-save" @click="$emit('save')" /></div>`,
})

describe('theme editor publishing', () => {
  afterEach(() => { vi.clearAllMocks(); bgDirty.value = false; scopeSaveError.value = null })

  async function mountEditor(props: Record<string, unknown> = {}) {
    api.getThemeFile.mockResolvedValue({ content: ':root { --accent: #336699; }' } as never)
    api.updateThemeFile.mockResolvedValue({} as never)
    vi.mocked(client.listThemeFonts).mockResolvedValue([])
    vi.mocked(client.getThemeBackground).mockResolvedValue({ value: null } as never)
    vi.mocked(client.getThemeDecoration).mockResolvedValue({ value: [] } as never)
    api.triggerBuild.mockResolvedValue(undefined as never)
    const wrapper = mount(FileThemeEditor, {
      props,
      global: {
        plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
        stubs: { UiEditor: UiEditorStub, FixturePreview: true, EditorToolbarNav: true, MediaPickerModal: true, teleport: true },
      },
    })
    await flushPromises()
    return wrapper
  }
  const editor = (w: Awaited<ReturnType<typeof mountEditor>>) => w.getComponent(UiEditorStub)

  it('asks the editor to publish', async () => {
    const wrapper = await mountEditor()
    expect(editor(wrapper).props('publishes')).toBe(true)
    wrapper.unmount()
  })

  it('writes and builds once on Publish, and reports a failed build until it is published again', async () => {
    const wrapper = await mountEditor()
    api.triggerBuild.mockRejectedValueOnce(new Error('Build failed'))
    await wrapper.get('[data-testid="stub-save"]').trigger('click')
    await flushPromises()
    expect(api.updateThemeFile).toHaveBeenCalledTimes(1)
    expect(api.triggerBuild).toHaveBeenCalledTimes(1)
    expect(editor(wrapper).props('saveStatus')).toBe('error')

    await wrapper.get('[data-testid="stub-save"]').trigger('click')
    await flushPromises()
    expect(api.triggerBuild).toHaveBeenCalledTimes(2)
    expect(editor(wrapper).props('saveStatus')).toBe('saved')
    wrapper.unmount()
  })

  it('names the leave prompt action Publish', async () => {
    bgDirty.value = true
    const wrapper = await mountEditor()
    const result = navigation.leave!()
    await flushPromises()
    expect(wrapper.get('[data-testid="leave-save"]').text()).toBe('Publish')
    await wrapper.get('[data-testid="leave-stay"]').trigger('click')
    expect(await result).toBe(false)
    wrapper.unmount()
  })

  describe('in a token theme', () => {
    // A stored override for a path the theme no longer maps: the full override
    // set drops it, so Publish writes the tokens first. The page scope's save
    // is the write after it.
    async function mountTokenEditor() {
      vi.mocked(client.listSpaces).mockResolvedValue([])
      vi.mocked(client.getSettings).mockResolvedValue({ config: {} } as never)
      vi.mocked(client.getThemeTokens).mockResolvedValue({
        values: { 'color.accent': '#336699' }, cssVars: { 'color.accent': '--accent' },
        overrides: { 'color.gone': '#000000' }, darkValues: {}, darkOverrides: {},
      } as never)
      return mountEditor({ tokenMode: true })
    }

    it('says some changes are live when a later write fails after the tokens were written', async () => {
      const wrapper = await mountTokenEditor()
      scopeSaveError.value = new Error('disk full')
      await wrapper.get('[data-testid="stub-save"]').trigger('click')
      await flushPromises()
      expect(client.putThemeTokens).toHaveBeenCalledTimes(1)
      expect(wrapper.get('[data-testid="publish-state"]').text()).toBe('Publish failed. Some changes are live.')
      wrapper.unmount()
    })

    it('says the previous version is still live when the first write fails', async () => {
      const wrapper = await mountTokenEditor()
      vi.mocked(client.putThemeTokens).mockRejectedValueOnce(new Error('disk full'))
      await wrapper.get('[data-testid="stub-save"]').trigger('click')
      await flushPromises()
      expect(wrapper.get('[data-testid="publish-state"]').text()).toBe('Publish failed. The previous version is still live.')
      wrapper.unmount()
    })
  })
})

// The Background panel of a token theme edits effects only, so the page
// background colour belongs with the other site colours there. A theme edited
// as a stylesheet sets it in the Background panel.
describe('page background colour', () => {
  afterEach(() => vi.clearAllMocks())

  const PanelStub = defineComponent({
    name: 'UiEditor',
    props: { groups: Array, activeGroup: String },
    emits: ['save', 'update:activeGroup'],
    template: '<div><slot name="toolbar-start" /><slot name="config" /><button data-testid="stub-save" @click="$emit(\'save\')" /></div>',
  })

  async function mountPanels(tokenMode: boolean, componentColors: Record<string, string> = {}, fonts: FontFamily[] = []) {
    vi.mocked(client.listSpaces).mockResolvedValue([])
    vi.mocked(client.getSettings).mockResolvedValue({ config: {} } as never)
    vi.mocked(client.getComponentConfig).mockResolvedValue({ values: componentColors } as never)
    vi.mocked(client.listThemeFonts).mockResolvedValue(fonts)
    vi.mocked(client.getThemeBackground).mockResolvedValue({ value: null } as never)
    vi.mocked(client.getThemeDecoration).mockResolvedValue({ value: [] } as never)
    api.getThemeFile.mockResolvedValue({ content: ':root { --bg: #fafafa; --fg: #222222; --accent: #2563eb; }' } as never)
    vi.mocked(client.getThemeTokens).mockResolvedValue({
      values: { 'color.paper': '#fafafa', 'color.ink': '#222222' },
      darkValues: { 'color.paper': '#141414', 'color.ink': '#e8e8e8' },
      cssVars: { 'color.paper': '--bg', 'color.ink': '--fg' },
      overrides: {}, darkOverrides: {},
    } as never)
    const wrapper = mount(FileThemeEditor, {
      attachTo: document.body,
      props: { tokenMode },
      global: {
        plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
        stubs: { UiEditor: PanelStub, FixturePreview: true, EditorToolbarNav: true, MediaPickerModal: true, SearchSelect: true, teleport: true },
      },
    })
    await flushPromises()
    return wrapper
  }

  const siteLabels = (w: Awaited<ReturnType<typeof mountPanels>>) =>
    w.getComponent({ name: 'ColorScopeOverview' }).props('groups')
      .find((g: { name: string }) => g.name === 'site').colors.map((c: { label: string }) => c.label)

  it('is set, previewed and saved per mode with the site colours of a token theme', async () => {
    const wrapper = await mountPanels(true)
    expect(siteLabels(wrapper)).toEqual(['Background', 'Foreground'])

    await wrapper.get('.color-scope-card').trigger('click')
    const background = () => wrapper.getComponent({ name: 'ColorScopeDetail' }).get('input')
    expect(background().element.value).toBe('#fafafa')
    await background().setValue('#ffeedd')
    expect(patchPreview).toHaveBeenLastCalledWith(null, { variables: { '--bg': '#ffeedd' } })

    await wrapper.findAll('button').find(b => b.text() === 'Dark')!.trigger('click')
    expect(background().element.value).toBe('#141414')
    await background().setValue('#101820')
    expect(patchPreview).toHaveBeenLastCalledWith(null, { variables: { '--bg': '#101820' } })

    await wrapper.get('[data-testid="stub-save"]').trigger('click')
    await flushPromises()
    expect(client.putThemeTokens).toHaveBeenCalledWith(
      'my-theme', { light: { 'color.paper': '#ffeedd' }, dark: { 'color.paper': '#101820' } }, 'default',
    )
    wrapper.unmount()
  })

  // The pressed button is replaced by the other view, which would drop the focus.
  it('moves the focus to Back in an opened group, and back to that group\'s button', async () => {
    const wrapper = await mountPanels(true, { placeholder_bg: '#111111' })
    const groups = () => wrapper.findAll<HTMLButtonElement>('.color-scope-card')
    expect(groups().map(g => g.get('.font-semibold').text())).toEqual(['Site', 'Spoiler'])
    groups()[1]!.element.focus()
    await groups()[1]!.trigger('click')
    await flushPromises()
    const back = wrapper.getComponent({ name: 'ColorScopeDetail' }).get('button')
    expect(document.activeElement === back.element).toBe(true)
    await back.trigger('click')
    await flushPromises()
    expect(document.activeElement === groups()[1]!.element).toBe(true)
    wrapper.unmount()
  })

  it.each([[true], [false]])('offers the theme\'s own fonts on opening, token theme %s', async (tokenMode) => {
    const wrapper = await mountPanels(tokenMode, {}, [
      { family: 'Lora', files: [{ filename: 'lora.woff2', format: 'woff2', weight: '400', style: 'normal', size: 4096 }] },
    ])
    wrapper.getComponent(PanelStub).vm.$emit('update:activeGroup', 'typography')
    await flushPromises()
    expect(wrapper.findAllComponents({ name: 'SearchSelect' }).flatMap(select => select.props('options') as unknown[]))
      .toContainEqual({ name: 'Lora', slug: '"Lora", sans-serif' })
    wrapper.unmount()
  })

  describe('uploaded font files', () => {
    const font = (family: string): FontFamily => ({
      family,
      files: [{ filename: `${family}.woff2`, format: 'woff2', weight: '400', style: 'normal', size: 4096 }],
    })
    const list = vi.mocked(client.listThemeFonts)
    let wrapper: Awaited<ReturnType<typeof mountPanels>>
    const manager = () => wrapper.getComponent(FontManager)
    const listed = () => manager().findAll('.font-mono').map(row => row.text())
    const tab = (label: 'Select' | 'Upload') =>
      wrapper.findAll('button').find(button => button.text().startsWith(label))!.trigger('click')

    afterEach(() => {
      wrapper?.unmount()
      list.mockReset()
    })

    async function openUploads() {
      wrapper = await mountPanels(false, {}, [font('a'), font('b')])
      wrapper.getComponent(PanelStub).vm.$emit('update:activeGroup', 'typography')
      await flushPromises()
      await tab('Upload')
      expect(list).toHaveBeenCalledExactlyOnceWith('my-theme')
      expect(listed()).toEqual(['a.woff2', 'b.woff2'])
    }

    async function remove(filename: string) {
      vi.mocked(client.deleteThemeFont).mockResolvedValueOnce({ deleted: filename })
      await manager().get(`[aria-label="Delete ${filename}"]`).trigger('click')
      await manager().get('[data-testid="confirm-modal-confirm"]').trigger('click')
      await flushPromises()
    }

    function expectDeleteRefreshes(total: number) {
      expect(list).toHaveBeenCalledTimes(total)
      expect(list).toHaveBeenNthCalledWith(total - 1, 'my-theme')
      expect(list).toHaveBeenNthCalledWith(total, 'my-theme')
      const build = api.triggerBuild.mock.invocationCallOrder.at(-1)!
      expect(list.mock.invocationCallOrder.at(-2)!).toBeLessThan(build)
      expect(list.mock.invocationCallOrder.at(-1)!).toBeGreaterThan(build)
    }

    async function reopenUploads() {
      await tab('Select')
      await tab('Upload')
      await flushPromises()
    }

    it('keeps both files deleted when an earlier refresh arrives last', async () => {
      await openUploads()
      let finish!: (fonts: FontFamily[]) => void
      const earlier = new Promise<FontFamily[]>(resolve => { finish = resolve })
      list.mockResolvedValueOnce([font('b')]).mockReturnValueOnce(earlier)
      await remove('a.woff2')
      expectDeleteRefreshes(3)
      list.mockResolvedValue([])
      await remove('b.woff2')
      expectDeleteRefreshes(5)
      expect(listed()).toEqual([])

      finish([font('b')])
      await flushPromises()
      await reopenUploads()
      expect(listed()).toEqual([])
    })

    it('keeps a confirmed deletion after both refreshes fail and Upload reopens', async () => {
      await openUploads()
      list.mockRejectedValue(new Error('Font list unavailable'))
      await remove('a.woff2')
      expectDeleteRefreshes(3)
      await reopenUploads()
      expect(listed()).toEqual(['b.woff2'])
    })

    it('lists a deleted filename again after a successful upload', async () => {
      await openUploads()
      list.mockRejectedValue(new Error('Font list unavailable'))
      await remove('a.woff2')
      expectDeleteRefreshes(3)
      expect(listed()).toEqual(['b.woff2'])

      const uploaded = [font('a'), font('b')]
      const file = new File(['x'], 'a.woff2')
      const upload = vi.mocked(client.uploadThemeFont)
      upload.mockResolvedValueOnce(uploaded)
      list.mockResolvedValue(uploaded)
      const picker = manager().get<HTMLInputElement>('input[type="file"]')
      Object.defineProperty(picker.element, 'files', { value: [file], configurable: true })
      await picker.trigger('change')
      await flushPromises()
      expect(upload).toHaveBeenCalledExactlyOnceWith('my-theme', file)
      expect(upload.mock.calls[0]![1]).toBe(file)
      expect(list).toHaveBeenCalledTimes(4)
      expect(list).toHaveBeenNthCalledWith(4, 'my-theme')
      expect(list.mock.invocationCallOrder[3]!).toBeGreaterThan(upload.mock.invocationCallOrder[0]!)
      expect(listed()).toEqual(['a.woff2', 'b.woff2'])
      await reopenUploads()
      expect(listed()).toEqual(['a.woff2', 'b.woff2'])
    })
  })

  it('stays in the Background panel of a theme edited as a stylesheet', async () => {
    const wrapper = await mountPanels(false)
    expect(siteLabels(wrapper)).toEqual(['Foreground', 'Accent'])
    wrapper.getComponent(PanelStub).vm.$emit('update:activeGroup', 'background')
    await flushPromises()
    expect(wrapper.getComponent({ name: 'BackgroundPanel' }).text()).toContain('Background color')
    wrapper.unmount()
  })
})

describe('Light and Dark buttons', () => {
  // The active Light button takes the colours of a selected item; the warning tint is for things that need the user.
  it('draws the active Light button as a selected item', async () => {
    api.getThemeFile.mockResolvedValue({ content: ':root { --accent: #336699; }' } as never)
    vi.mocked(client.listThemeFonts).mockResolvedValue([])
    vi.mocked(client.getThemeBackground).mockResolvedValue({ value: null } as never)
    vi.mocked(client.getThemeDecoration).mockResolvedValue({ value: [] } as never)
    const wrapper = mount(FileThemeEditor, {
      global: {
        plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
        stubs: { UiEditor: { template: '<div><slot name="toolbar-start" /></div>' }, FixturePreview: true, EditorToolbarNav: true, MediaPickerModal: true, teleport: true },
      },
    })
    await flushPromises()
    const light = wrapper.findAll('button').find(b => b.text() === 'Light')!
    expect(light.classes()).toEqual(expect.arrayContaining(['bg-admin-accent-soft', 'text-admin-accent-text']))
    wrapper.unmount()
  })
})
