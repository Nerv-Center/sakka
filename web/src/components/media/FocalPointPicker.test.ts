import { afterEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { enableAutoUnmount, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import FocalPointPicker from './FocalPointPicker.vue'
import type { FocalPoint } from '@/api/media-metadata'

enableAutoUnmount(afterEach)

function mountPicker(props: { modelValue: FocalPoint | null; disabled?: boolean; suggested?: FocalPoint | null; cover?: boolean }) {
  return mount(FocalPointPicker, {
    props: { src: '/media/photo.jpg', ...props },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
    attachTo: document.body,
  })
}

const button = (w: VueWrapper, label: string) => w.findAll('button').find(b => b.text() === label)
const labels = (w: VueWrapper) => w.findAll('button').map(b => b.text())

/** Gives the image box a 400x200 layout at the top left of the page, as jsdom lays nothing out. */
function stubImageBox(w: VueWrapper) {
  const box = w.get('[data-testid="focal-picker-image"]')
  box.element.getBoundingClientRect = () => ({
    left: 0, top: 0, right: 400, bottom: 200, width: 400, height: 200, x: 0, y: 0, toJSON: () => ({}),
  })
  return box
}

describe('FocalPointPicker', () => {
  it('click_sets_point_in_ten_thousandths', async () => {
    const w = mountPicker({ modelValue: null })
    await button(w, 'Set')!.trigger('click')
    const box = stubImageBox(w)
    await box.trigger('click', { clientX: 100, clientY: 150 })
    // The placed point shows before it is saved.
    expect(w.text()).toContain('25%, 75%')
    expect(w.emitted('update:modelValue')).toBeUndefined()

    await button(w, 'Done')!.trigger('click')
    expect(w.emitted('update:modelValue')).toEqual([[{ x: 2500, y: 7500 }]])
    // Done leaves picking mode.
    expect(button(w, 'Done')).toBeUndefined()
  })

  it('shows the saved point as whole percentages and a solid ring, and a suggestion as a dashed ring', () => {
    const w = mountPicker({ modelValue: { x: 3049, y: 7000 }, suggested: { x: 4800, y: 2600 } })
    expect(w.text()).toContain('30%, 70%')
    const saved = w.get('[data-testid="focal-picker-point"]')
    expect(saved.classes()).not.toContain('border-dashed')
    expect(saved.attributes('style')).toContain('left: 30.49%')
    const suggested = w.get('[data-testid="focal-picker-suggested"]')
    expect(suggested.classes()).toContain('border-dashed')
    expect(suggested.attributes('style')).toContain('top: 26%')
  })

  it('offers Set without a point and Change with one', () => {
    expect(labels(mountPicker({ modelValue: null }))).toContain('Set')
    expect(labels(mountPicker({ modelValue: { x: 5000, y: 5000 } }))).toContain('Change')
  })

  it('escape_leaves_without_saving', async () => {
    const w = mountPicker({ modelValue: { x: 5000, y: 5000 } })
    await button(w, 'Change')!.trigger('click')
    const box = stubImageBox(w)
    await box.trigger('click', { clientX: 100, clientY: 50 })
    expect(w.text()).toContain('25%, 25%')

    await box.trigger('keydown', { key: 'Escape' })
    expect(w.emitted('update:modelValue')).toBeUndefined()
    expect(button(w, 'Done')).toBeUndefined()
    expect(button(w, 'Change')).toBeDefined()
    expect(w.text()).toContain('50%, 50%')
  })

  it('escape_does_not_reach_window_listeners', async () => {
    const seen = vi.fn()
    window.addEventListener('keydown', seen)
    try {
      const w = mountPicker({ modelValue: { x: 5000, y: 5000 } })
      await button(w, 'Change')!.trigger('click')
      await w.get('[data-testid="focal-picker-image"]').trigger('keydown', { key: 'Escape' })
      expect(button(w, 'Change')).toBeDefined()
      expect(seen.mock.calls.filter(([event]) => (event as KeyboardEvent).key === 'Escape')).toEqual([])
    } finally { window.removeEventListener('keydown', seen) }
  })

  it('set_focuses_the_image_box', async () => {
    const w = mountPicker({ modelValue: null })
    expect(w.get('[data-testid="focal-picker-image"]').attributes('tabindex')).toBeUndefined()
    await button(w, 'Set')!.trigger('click')
    await nextTick()
    const box = w.get('[data-testid="focal-picker-image"]')
    expect(box.attributes('tabindex')).toBe('0')
    expect(document.activeElement).toBe(box.element)
    expect(box.attributes('aria-label')).toBe('Focal point not set')
  })

  it('arrow_keys_move_point', async () => {
    const w = mountPicker({ modelValue: { x: 2500, y: 7500 } })
    await button(w, 'Change')!.trigger('click')
    const box = w.get('[data-testid="focal-picker-image"]')
    expect(box.attributes('aria-label')).toBe('Focal point 25% across, 75% down')
    await box.trigger('keydown', { key: 'ArrowRight' })
    await box.trigger('keydown', { key: 'ArrowDown' })
    await box.trigger('keydown', { key: 'ArrowLeft' })
    await box.trigger('keydown', { key: 'ArrowLeft' })
    await box.trigger('keydown', { key: 'ArrowUp' })
    await box.trigger('keydown', { key: 'ArrowUp' })
    // Right 1, down 1, left 2, up 2: one percent left and one up of where it started.
    expect(w.text()).toContain('24%, 74%')
    expect(box.attributes('aria-label')).toBe('Focal point 24% across, 74% down')
    expect(w.emitted('update:modelValue')).toBeUndefined()
  })

  it('arrow_keys_start_from_the_center_without_a_point', async () => {
    const w = mountPicker({ modelValue: null })
    await button(w, 'Set')!.trigger('click')
    await w.get('[data-testid="focal-picker-image"]').trigger('keydown', { key: 'ArrowRight' })
    expect(w.text()).toContain('51%, 50%')
  })

  it('shift_arrow_moves_ten_percent', async () => {
    const w = mountPicker({ modelValue: { x: 5000, y: 5000 } })
    await button(w, 'Change')!.trigger('click')
    const box = w.get('[data-testid="focal-picker-image"]')
    await box.trigger('keydown', { key: 'ArrowRight', shiftKey: true })
    await box.trigger('keydown', { key: 'ArrowUp', shiftKey: true })
    expect(w.text()).toContain('60%, 40%')
  })

  it('arrow_keys_clamp_at_edges', async () => {
    const w = mountPicker({ modelValue: { x: 300, y: 9800 } })
    await button(w, 'Change')!.trigger('click')
    const box = w.get('[data-testid="focal-picker-image"]')
    await box.trigger('keydown', { key: 'ArrowLeft', shiftKey: true })
    await box.trigger('keydown', { key: 'ArrowDown', shiftKey: true })
    expect(w.text()).toContain('0%, 100%')
    await button(w, 'Done')!.trigger('click')
    expect(w.emitted('update:modelValue')).toEqual([[{ x: 0, y: 10000 }]])
  })

  it('enter_finishes_with_the_moved_point', async () => {
    const w = mountPicker({ modelValue: { x: 5000, y: 5000 } })
    await button(w, 'Change')!.trigger('click')
    const box = w.get('[data-testid="focal-picker-image"]')
    await box.trigger('keydown', { key: 'ArrowRight', shiftKey: true })
    await box.trigger('keydown', { key: 'Enter' })
    expect(w.emitted('update:modelValue')).toEqual([[{ x: 6000, y: 5000 }]])
    expect(button(w, 'Done')).toBeUndefined()
  })

  it('ignores other keys so the surrounding page keeps them', async () => {
    const seen = vi.fn()
    window.addEventListener('keydown', seen)
    try {
      const w = mountPicker({ modelValue: { x: 5000, y: 5000 } })
      await button(w, 'Change')!.trigger('click')
      await w.get('[data-testid="focal-picker-image"]').trigger('keydown', { key: 'Tab' })
      expect(seen).toHaveBeenCalledTimes(1)
      expect(button(w, 'Done')).toBeDefined()
    } finally { window.removeEventListener('keydown', seen) }
  })

  it('suggested_ring_hidden_in_cover_mode', () => {
    const suggested = { x: 4800, y: 2600 }
    expect(mountPicker({ modelValue: null, suggested, cover: true }).find('[data-testid="focal-picker-suggested"]').exists()).toBe(false)
    expect(mountPicker({ modelValue: null, suggested }).find('[data-testid="focal-picker-suggested"]').exists()).toBe(true)
  })

  it('clear_emits_null', async () => {
    const w = mountPicker({ modelValue: { x: 5000, y: 5000 } })
    await button(w, 'Change')!.trigger('click')
    await button(w, 'Clear')!.trigger('click')
    expect(w.emitted('update:modelValue')).toEqual([[null]])
    expect(button(w, 'Done')).toBeUndefined()
  })

  it('ignores clicks on the image outside picking mode', async () => {
    const w = mountPicker({ modelValue: null })
    const box = stubImageBox(w)
    await box.trigger('click', { clientX: 100, clientY: 150 })
    expect(w.text()).toContain('Not set')
    expect(w.emitted('update:modelValue')).toBeUndefined()
  })

  it('disabled_hides_controls', () => {
    const w = mountPicker({ modelValue: { x: 5000, y: 5000 }, disabled: true })
    expect(labels(w)).toEqual([])
    expect(w.text()).toContain('50%, 50%')
    const empty = mountPicker({ modelValue: null, disabled: true })
    expect(labels(empty)).toEqual([])
    expect(empty.text()).toContain('Not set')
  })
})
