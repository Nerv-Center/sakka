import { afterEach, expect, it, vi } from 'vitest'
import { config, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ImageControls from './ImageControls.vue'
import RangeSlider from '../ui/RangeSlider.vue'
import SegmentedControl from '../ui/SegmentedControl.vue'
import type { MediaControlState } from '../../editor/visual/media-edit'
import { getMediaMetadata } from '@/api/media-metadata'
vi.mock('@/api/media-metadata', () => ({ getMediaMetadata: vi.fn().mockResolvedValue({ can_edit: true }) }))
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]

const state: MediaControlState = { name: 'blog/karens-prison-1.png', align: 'center', fit: 'contain', widthPercent: 75, scaling: 'smooth', alt: 'The east wing', caption: 'Wait…', decorative: false }
const wrappers: VueWrapper[] = []
afterEach(() => { wrappers.splice(0).forEach(wrapper => wrapper.unmount()); vi.unstubAllGlobals() })
function mountControls(props: { state?: MediaControlState; anchor?: DOMRect; bounds?: DOMRect } = {}) {
  const bounds = props.bounds ?? new DOMRect(0, 0, window.innerWidth, window.innerHeight)
  const wrapper = mount(ImageControls, { props: { state: props.state ?? state, anchor: props.anchor ?? new DOMRect(100, 120, 400, 300), bounds }, attachTo: document.body })
  wrappers.push(wrapper)
  return wrapper
}
const segments = (wrapper: VueWrapper, label: string) => wrapper.findAllComponents(SegmentedControl).find(control => control.props('ariaLabel') === label)!
/** Moves the slider without releasing it: `input` events only. */
async function drag(wrapper: VueWrapper, value: string) {
  const slider = wrapper.get('input[type="range"]')
  ;(slider.element as HTMLInputElement).value = value
  await slider.trigger('input')
}
const field = (wrapper: VueWrapper, label: string) => wrapper.findAll('label').find(item => item.text().startsWith(label))!.get('input')

it('shows the name and all six controls', () => {
  const wrapper = mountControls()
  const group = wrapper.get('[role="group"]')
  expect(group.attributes('aria-label')).toBe('karens-prison-1.png')
  const name = wrapper.get('.image-controls-name')
  expect(name.text()).toBe('karens-prison-1.png')
  expect(name.attributes('title')).toBe('blog/karens-prison-1.png')
  expect(wrapper.find('button[aria-label="Close"] .i-carbon-close').exists()).toBe(true)
  const align = segments(wrapper, 'Align')
  expect(align.props('modelValue')).toBe('center')
  expect(align.props('options')).toEqual([
    { value: 'left', label: 'Left', icon: 'i-carbon-text-align-left' },
    { value: 'center', label: 'Centre', icon: 'i-carbon-text-align-center' },
    { value: 'right', label: 'Right', icon: 'i-carbon-text-align-right' }])
  expect(segments(wrapper, 'Fit').props()).toMatchObject({ modelValue: 'contain', options: [{ value: 'contain', label: 'Contain' }, { value: 'cover', label: 'Cover' }, { value: 'stretch', label: 'Stretch' }] })
  expect(segments(wrapper, 'Scaling').props()).toMatchObject({ modelValue: 'smooth', options: [{ value: 'smooth', label: 'Smooth' }, { value: 'pixelated', label: 'Pixelated' }] })
  expect(wrapper.getComponent(RangeSlider).props()).toMatchObject({ modelValue: 75, min: 1, max: 100, step: 1, unit: '%', snaps: [25, 50, 75, 100], label: 'Width' })
  expect((field(wrapper, 'Alt text').element as HTMLInputElement).value).toBe('The east wing')
  expect((field(wrapper, 'Caption').element as HTMLInputElement).value).toBe('Wait…')
  expect(wrapper.findAll('.image-controls-actions button').map(button => button.text())).toEqual(['Replace', 'Remove'])
})

it('draws a width the slider cannot show at 100', () => {
  const { widthPercent: _, ...auto } = state
  expect(mountControls({ state: auto }).getComponent(RangeSlider).props('modelValue')).toBe(100)
})

it('emits one width change when the slider is released', async () => {
  const wrapper = mountControls()
  for (const value of ['60', '55', '50']) await drag(wrapper, value)
  expect(wrapper.emitted('change')).toBeUndefined()
  await wrapper.get('input[type="range"]').trigger('change')
  expect(wrapper.emitted('change')).toEqual([[{ name: 'width', percent: 50 }]])
})

it('emits alt text on change, not per keystroke', async () => {
  const wrapper = mountControls()
  const alt = field(wrapper, 'Alt text')
  for (const text of ['T', 'Th', 'The yard']) { (alt.element as HTMLInputElement).value = text; await alt.trigger('input') }
  expect(wrapper.emitted('change')).toBeUndefined()
  await alt.trigger('change')
  const caption = field(wrapper, 'Caption')
  await caption.setValue('The east wing at dusk')
  expect(wrapper.emitted('change')).toEqual([[{ name: 'alt', text: 'The yard' }], [{ name: 'caption', text: 'The east wing at dusk' }]])
})

it('emits each choice of align, fit and scaling at once', async () => {
  const wrapper = mountControls()
  await segments(wrapper, 'Align').get('button[aria-label="Right"]').trigger('click')
  await segments(wrapper, 'Fit').findAll('button').find(button => button.text() === 'Stretch')!.trigger('click')
  await segments(wrapper, 'Scaling').findAll('button').find(button => button.text() === 'Pixelated')!.trigger('click')
  expect(wrapper.emitted('change')).toEqual([[{ name: 'align', value: 'right' }], [{ name: 'fit', value: 'stretch' }], [{ name: 'scaling', value: 'pixelated' }]])
})

it('emits no change for a value equal to the one shown', async () => {
  const wrapper = mountControls()
  await segments(wrapper, 'Align').get('button[aria-label="Centre"]').trigger('click')
  await segments(wrapper, 'Fit').findAll('button').find(button => button.text() === 'Contain')!.trigger('click')
  await segments(wrapper, 'Scaling').findAll('button').find(button => button.text() === 'Smooth')!.trigger('click')
  await drag(wrapper, '40'); await drag(wrapper, '75')
  await wrapper.get('input[type="range"]').trigger('change')
  await field(wrapper, 'Alt text').trigger('change')
  // The caption shows `Wait…` for the source `[Wait...]`; leaving it as shown rewrites nothing.
  await field(wrapper, 'Caption').trigger('change')
  const auto = mountControls({ state: { ...state, widthPercent: undefined } })
  await auto.get('input[type="range"]').trigger('change')
  expect(wrapper.emitted('change')).toBeUndefined()
  expect(auto.emitted('change')).toBeUndefined()
})

it('shows the new state after a change', async () => {
  const wrapper = mountControls()
  await wrapper.setProps({ state: { ...state, alt: 'Saved', widthPercent: 50 } })
  expect((field(wrapper, 'Alt text').element as HTMLInputElement).value).toBe('Saved')
  expect(wrapper.getComponent(RangeSlider).props('modelValue')).toBe(50)
})

it('keeps the slider at the value the writer moved it to until reset', async () => {
  const wrapper = mountControls()
  await drag(wrapper, '60'); await wrapper.get('input[type="range"]').trigger('change')
  await wrapper.setProps({ state: { ...state, widthPercent: 40 } })
  expect(wrapper.getComponent(RangeSlider).props('modelValue')).toBe(60)
  ;(wrapper.vm as unknown as { reset(): void }).reset(); await wrapper.vm.$nextTick()
  expect(wrapper.getComponent(RangeSlider).props('modelValue')).toBe(40)
  await wrapper.setProps({ state: { ...state, widthPercent: 30 } })
  expect(wrapper.getComponent(RangeSlider).props('modelValue')).toBe(30)
})
it('emits nothing for a slider released at the source width, and follows the state again', async () => {
  const wrapper = mountControls({ state: { ...state, widthPercent: 50 } })
  await drag(wrapper, '70'); await drag(wrapper, '50'); await wrapper.get('input[type="range"]').trigger('change')
  expect(wrapper.emitted('change')).toBeUndefined()
  await wrapper.setProps({ state: { ...state, widthPercent: undefined } })
  expect(wrapper.getComponent(RangeSlider).props('modelValue')).toBe(100)
})
it('keeps a text draft while the field has focus, and shows the state once it has not', async () => {
  const wrapper = mountControls()
  const caption = field(wrapper, 'Caption'), input = caption.element as HTMLInputElement
  input.focus(); input.value = 'Draft'; await caption.trigger('input')
  await wrapper.setProps({ state: { ...state, caption: 'Other' } })
  expect(input.value).toBe('Draft')
  input.blur()
  await wrapper.setProps({ state: { ...state, caption: 'Later' } })
  expect(input.value).toBe('Later')
})
it('compares a chosen value with the state', async () => {
  const wrapper = mountControls()
  await segments(wrapper, 'Align').get('button[aria-label="Right"]').trigger('click')
  await segments(wrapper, 'Align').get('button[aria-label="Right"]').trigger('click')
  expect(wrapper.emitted('change')).toEqual([[{ name: 'align', value: 'right' }], [{ name: 'align', value: 'right' }]])
  expect(segments(wrapper, 'Align').props('modelValue')).toBe('center')
})
it('reset shows the state again in every control', async () => {
  const wrapper = mountControls()
  await field(wrapper, 'Caption').setValue('Refused')
  await segments(wrapper, 'Align').get('button[aria-label="Right"]').trigger('click')
  await drag(wrapper, '30'); await wrapper.get('input[type="range"]').trigger('change')
  ;(wrapper.vm as unknown as { reset(): void }).reset(); await wrapper.vm.$nextTick()
  expect((field(wrapper, 'Caption').element as HTMLInputElement).value).toBe('Wait…')
  expect(segments(wrapper, 'Align').props('modelValue')).toBe('center')
  expect(wrapper.getComponent(RangeSlider).props('modelValue')).toBe(75)
})

it('emits replace, remove and close', async () => {
  const wrapper = mountControls()
  const [replace, remove] = wrapper.findAll('.image-controls-actions button')
  await replace!.trigger('click'); await remove!.trigger('click')
  await wrapper.get('button[aria-label="Close"]').trigger('click')
  await field(wrapper, 'Caption').trigger('keydown', { key: 'Escape' })
  expect(wrapper.emitted('replace')).toEqual([[]])
  expect(wrapper.emitted('remove')).toEqual([[]])
  expect(wrapper.emitted('close')).toEqual([[], []])
})

it('sits right of the picture, top-aligned, when it fits', () => {
  vi.stubGlobal('innerWidth', 1280); vi.stubGlobal('innerHeight', 800)
  const style = (mountControls({ anchor: new DOMRect(100, 120, 600, 300), bounds: new DOMRect(0, 0, 1280, 800) }).get('[role="group"]').element as HTMLElement).style
  expect([style.left, style.top]).toEqual(['716px', '120px'])
})

it('is placed on the left when there is no room on the right, and never outside the viewport', async () => {
  vi.stubGlobal('innerWidth', 1000); vi.stubGlobal('innerHeight', 600)
  const left = (mountControls({ anchor: new DOMRect(400, -200, 560, 300), bounds: new DOMRect(0, 0, 1000, 600) }).get('[role="group"]').element as HTMLElement).style
  expect([left.left, left.top]).toEqual(['104px', '16px'])
  // No room on either side: below the picture, kept inside the viewport with the whole panel's height.
  vi.stubGlobal('innerWidth', 700)
  const height = vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(400)
  try {
    const wrapper = mountControls({ anchor: new DOMRect(200, 100, 480, 900), bounds: new DOMRect(0, 0, 700, 600) })
    await wrapper.vm.$nextTick()
    const below = (wrapper.get('[role="group"]').element as HTMLElement).style
    expect([below.left, below.top]).toEqual(['200px', '184px'])
  } finally { height.mockRestore() }
})

// The editor's scroll area at 1280x800, right of the 52 px navigation rail.
const editorArea = new DOMRect(52, 115, 1228, 650)
const placed = (anchor: DOMRect) => (mountControls({ anchor, bounds: editorArea }).get('[role="group"]').element as HTMLElement).style

it('is placed below a picture that fills the column, inside the editor area', async () => {
  vi.stubGlobal('innerWidth', 1280); vi.stubGlobal('innerHeight', 800)
  const height = vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(400)
  try {
    const wrapper = mountControls({ anchor: new DOMRect(312, 320, 708, 380), bounds: editorArea })
    await wrapper.vm.$nextTick()
    const style = (wrapper.get('[role="group"]').element as HTMLElement).style
    expect(style.left).toBe('312px')
    expect(parseFloat(style.top)).toBeLessThanOrEqual(765 - 16 - 400)
    expect(parseFloat(style.left)).toBeGreaterThanOrEqual(68)
  } finally { height.mockRestore() }
})

it('judges the room beside the picture against the editor area', () => {
  vi.stubGlobal('innerWidth', 1280); vi.stubGlobal('innerHeight', 800)
  expect(placed(new DOMRect(400, 320, 500, 380)).left).toBe('916px')
  expect(placed(new DOMRect(380, 320, 720, 380)).left).toBe('84px')
  // An editor area narrower than the window: there is room on the right of the window, not of the area.
  // Measured against the window the panel would sit right of the picture, at 716.
  const narrow = (mountControls({ anchor: new DOMRect(400, 320, 300, 380), bounds: new DOMRect(52, 115, 948, 650) }).get('[role="group"]').element as HTMLElement).style
  expect(narrow.left).toBe('104px')
})

it('keeps a panel taller than the editor area inside the window', async () => {
  const height = vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(400)
  const top = async (windowHeight: number) => {
    vi.stubGlobal('innerWidth', 1280); vi.stubGlobal('innerHeight', windowHeight)
    const wrapper = mountControls({ anchor: new DOMRect(400, 320, 300, 380), bounds: new DOMRect(52, 115, 1228, 300) })
    await wrapper.vm.$nextTick()
    return (wrapper.get('[role="group"]').element as HTMLElement).style.top
  }
  try {
    // The area's top margin would put the panel's bottom below a 500 px window.
    expect(await top(500)).toBe('84px')
    // In a taller window the area's top margin wins over its bottom one.
    expect(await top(900)).toBe('131px')
  } finally { height.mockRestore() }
})

it('sends undo and redo keys outside the text fields to the document', async () => {
  const wrapper = mountControls()
  const mod = { ctrlKey: true }
  const align = segments(wrapper, 'Align').get('button[aria-label="Right"]')
  await align.trigger('keydown', { key: 'z', ...mod })
  await align.trigger('keydown', { key: 'Z', shiftKey: true, ...mod })
  await wrapper.get('input[type="range"]').trigger('keydown', { key: 'y', ...mod })
  await wrapper.get('.image-controls-actions button').trigger('keydown', { key: 'z', ...mod })
  expect(wrapper.emitted('undo')).toEqual([[], []])
  expect(wrapper.emitted('redo')).toEqual([[], []])
})

it('leaves undo in the text fields to the field', async () => {
  const wrapper = mountControls()
  for (const label of ['Alt text', 'Caption']) {
    const event = new KeyboardEvent('keydown', { key: 'z', ctrlKey: true, bubbles: true, cancelable: true })
    field(wrapper, label).element.dispatchEvent(event)
    expect(event.defaultPrevented).toBe(false)
  }
  const number = new KeyboardEvent('keydown', { key: 'y', ctrlKey: true, bubbles: true, cancelable: true })
  wrapper.get('input[type="number"]').element.dispatchEvent(number)
  expect(number.defaultPrevented).toBe(false)
  expect(wrapper.emitted('undo')).toBeUndefined()
  expect(wrapper.emitted('redo')).toBeUndefined()
})

it('empty_alt_shows_library_placeholder', async () => {
  vi.mocked(getMediaMetadata).mockResolvedValueOnce({ alt_text: 'The east wing from the yard', can_edit: true })
  const wrapper = mountControls({ state: { ...state, name: 'blog/library-alt.png', alt: '' } })
  await flushPromises()
  expect(getMediaMetadata).toHaveBeenCalledWith('blog/library-alt.png')
  const alt = field(wrapper, 'Alt text')
  expect((alt.element as HTMLInputElement).value).toBe('')
  expect(alt.attributes('placeholder')).toBe('The east wing from the yard')
  // The caption field gets no placeholder.
  expect(field(wrapper, 'Caption').attributes('placeholder')).toBeUndefined()
})

const decorativeBox = (wrapper: VueWrapper) => wrapper.findAll('label').find(item => item.text() === 'Decorative image')!.get('input[type="checkbox"]')

it('decorative_emits_and_disables_field', async () => {
  const wrapper = mountControls()
  const box = decorativeBox(wrapper)
  expect((box.element as HTMLInputElement).checked).toBe(false)
  expect(field(wrapper, 'Alt text').attributes('disabled')).toBeUndefined()
  await box.setValue(true)
  expect(wrapper.emitted('change')).toEqual([[{ name: 'decorative', value: true }]])
  // The document now has the flag and no alt text.
  await wrapper.setProps({ state: { ...state, alt: '', decorative: true } })
  const alt = field(wrapper, 'Alt text')
  expect(alt.attributes('disabled')).toBeDefined()
  expect((alt.element as HTMLInputElement).value).toBe('')
  await decorativeBox(wrapper).setValue(false)
  expect(wrapper.emitted('change')).toEqual([[{ name: 'decorative', value: true }], [{ name: 'decorative', value: false }]])
  await wrapper.setProps({ state: { ...state, alt: '', decorative: false } })
  expect(field(wrapper, 'Alt text').attributes('disabled')).toBeUndefined()
})

it('shows a decorative image with the box checked and the alt text field empty and disabled', async () => {
  vi.mocked(getMediaMetadata).mockResolvedValueOnce({ alt_text: 'Not shown on a decorative image', can_edit: true })
  // A hand-written call can keep alt text beside the flag; the page renders alt="" all the same.
  const wrapper = mountControls({ state: { ...state, name: 'blog/decorative.png', alt: 'Left over', decorative: true } })
  await flushPromises()
  expect((decorativeBox(wrapper).element as HTMLInputElement).checked).toBe(true)
  const alt = field(wrapper, 'Alt text')
  expect(alt.attributes('disabled')).toBeDefined()
  expect((alt.element as HTMLInputElement).value).toBe('')
  expect(alt.attributes('placeholder')).toBeUndefined()
})
