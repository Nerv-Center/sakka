import { describe, it, expect } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { ReferencePoint } from './RangeSlider.vue'
import RangeSlider from './RangeSlider.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

/** Replicates the reference bar calculation. */
function calcRefBars(value: number, refs: ReferencePoint[], toPx?: (v: number) => number) {
  const px = toPx ? toPx(value) : value
  return refs.map(r => ({
    label: r.label,
    value: r.value,
    percent: Math.round((px / r.value) * 100),
    overflow: px > r.value,
  }))
}

/** Replicates snap position calculation for marks. */
function snapPosition(snap: number, min: number, max: number): string {
  const range = max - min
  if (range === 0) return '0%'
  return `${((snap - min) / range) * 100}%`
}

describe('RangeSlider reference bars', () => {
  const screens: ReferencePoint[] = [
    { label: 'Mobile', value: 375 },
    { label: 'Tablet', value: 768 },
    { label: '1080p', value: 1920 },
  ]

  it('calculates percentages correctly', () => {
    const bars = calcRefBars(768, screens)
    expect(bars[0]!.percent).toBe(205)  // 768/375 = 204.8 → 205
    expect(bars[1]!.percent).toBe(100)  // 768/768 = 100
    expect(bars[2]!.percent).toBe(40)   // 768/1920 = 40
  })

  it('marks overflow when value exceeds reference', () => {
    const bars = calcRefBars(768, screens)
    expect(bars[0]!.overflow).toBe(true)   // 768 > 375
    expect(bars[1]!.overflow).toBe(false)  // 768 = 768, not >
    expect(bars[2]!.overflow).toBe(false)  // 768 < 1920
  })

  it('applies toPx conversion', () => {
    // 48rem → 768px at 16px/rem
    const bars = calcRefBars(48, screens, v => v * 16)
    expect(bars[1]!.percent).toBe(100) // 768px / 768 = 100%
  })

  it('works with non-screen references', () => {
    const timing: ReferencePoint[] = [
      { label: 'Instant', value: 100 },
      { label: 'Smooth', value: 400 },
    ]
    const bars = calcRefBars(300, timing)
    expect(bars[0]!.percent).toBe(300)  // 300/100
    expect(bars[1]!.percent).toBe(75)   // 300/400
  })

  it('returns empty for empty references', () => {
    expect(calcRefBars(100, [])).toEqual([])
  })
})

describe('RangeSlider snap position', () => {
  it('calculates correct percentage positions', () => {
    expect(snapPosition(50, 0, 100)).toBe('50%')
    expect(snapPosition(0, 0, 100)).toBe('0%')
    expect(snapPosition(100, 0, 100)).toBe('100%')
  })

  it('handles non-zero min', () => {
    expect(snapPosition(50, -50, 150)).toBe('50%') // (50 - -50) / 200 = 50%
    expect(snapPosition(-50, -50, 150)).toBe('0%')
    expect(snapPosition(150, -50, 150)).toBe('100%')
  })

  it('handles zero range', () => {
    expect(snapPosition(5, 5, 5)).toBe('0%')
  })
})

describe('RangeSlider reset logic', () => {
  it('isChanged when value differs from default', () => {
    const isChanged = (value: number, defaultValue?: number) =>
      defaultValue !== undefined && value !== defaultValue
    expect(isChanged(50, 100)).toBe(true)
    expect(isChanged(100, 100)).toBe(false)
    expect(isChanged(50, undefined)).toBe(false)
  })
})

describe('RangeSlider commit boundary', () => {
  it('updates continuously on range input and emits change only on release', async () => {
    const w = mount(RangeSlider, { props: { modelValue: 5, min: 0, max: 10 } })
    const slider = w.get('input[type="range"]')
    ;(slider.element as HTMLInputElement).value = '7'
    await slider.trigger('input')
    expect(w.emitted('update:modelValue')).toEqual([[7]])
    expect(w.emitted('change')).toBeUndefined()

    await slider.trigger('change')
    expect(w.emitted('change')?.some(args => args[0] === 7)).toBe(true)
  })

  it('emits change for numeric entry, reset, and snap clicks', async () => {
    const number = mount(RangeSlider, { props: { modelValue: 5, min: 0, max: 10, label: 'Value' } })
    const input = number.get('input[type="number"]')
    ;(input.element as HTMLInputElement).value = '8'
    await input.trigger('change')
    expect(number.emitted('change')?.some(args => args[0] === 8)).toBe(true)

    const reset = mount(RangeSlider, { props: { modelValue: 5, min: 0, max: 10, defaultValue: 3, label: 'Value' } })
    await reset.get('.rs-reset').trigger('click')
    expect(reset.emitted('change')?.some(args => args[0] === 3)).toBe(true)

    const snap = mount(RangeSlider, { props: { modelValue: 5, min: 0, max: 10, snaps: [2] } })
    await snap.get('.rs-snap-label').trigger('click')
    expect(snap.emitted('change')?.some(args => args[0] === 2)).toBe(true)
  })
})


describe('RangeSlider invalid numeric drafts', () => {
  it('rejects out-of-range entry visibly, without silently committing the minimum', async () => {
    const w = mount(RangeSlider, { props: { modelValue: 20, min: 20, max: 120, unit: 'rem', label: 'Width' } })
    const input = w.get('input[type="number"]')
    await input.setValue('19')
    expect(w.emitted('update:modelValue')).toBeUndefined()
    expect(input.attributes('aria-invalid')).toBe('true')
    expect(w.get('[role="alert"]').text()).toContain('20')
    expect(w.emitted('validity-change')?.at(-1)).toEqual([false])
    await input.setValue('24')
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual([24])
    expect(w.find('[role="alert"]').exists()).toBe(false)
    expect(w.emitted('validity-change')?.at(-1)).toEqual([true])
    w.unmount()
  })

  it('rejects empty and fractional drafts for whole-number fields, accepts fractional steps', async () => {
    const w = mount(RangeSlider, { props: { modelValue: 24, min: 20, max: 120, unit: 'rem' } })
    const input = w.get('input[type="number"]')
    await input.setValue('')
    expect(input.attributes('aria-invalid')).toBe('true')
    await input.setValue('24.5')
    expect(input.attributes('aria-invalid')).toBe('true')
    expect(w.emitted('update:modelValue')).toBeUndefined()
    await w.setProps({ step: 0.5 })
    await input.setValue('24.5')
    expect(w.emitted('update:modelValue')?.at(-1)).toEqual([24.5])
    w.unmount()
  })
})
