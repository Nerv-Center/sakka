import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { nextTick } from 'vue'
import { useDateFilter, type DatePreset } from './useDateFilter'

const presets: DatePreset[] = [
  { value: '7', label: 'Last 7 days', days: 7 },
  { value: '30', label: 'Last 30 days', days: 30 },
  { value: 'older', label: 'Older than 30 days', days: 30, mode: 'before' },
]

// Pin "now" to 2026-03-28T12:00:00Z for deterministic tests
const NOW = new Date('2026-03-28T12:00:00Z').getTime()

describe('useDateFilter', () => {
  beforeEach(() => { vi.useFakeTimers(); vi.setSystemTime(NOW) })
  afterEach(() => { vi.useRealTimers() })

  it('matches everything when no preset is selected', () => {
    const f = useDateFilter(presets)
    expect(f.matches('2020-01-01')).toBe(true)
    expect(f.matches('2026-03-28')).toBe(true)
  })

  it('filters "within" preset (last 7 days)', () => {
    const f = useDateFilter(presets)
    f.preset.value = '7'

    expect(f.matches('2026-03-28')).toBe(true)  // today
    expect(f.matches('2026-03-22')).toBe(true)  // 6 days ago
    expect(f.matches('2026-03-20')).toBe(false)  // 8 days ago
    expect(f.matches('2026-01-01')).toBe(false)
  })

  it('filters "before" preset (older than 30 days)', () => {
    const f = useDateFilter(presets)
    f.preset.value = 'older'

    expect(f.matches('2026-03-28')).toBe(false) // today
    expect(f.matches('2026-03-10')).toBe(false) // 18 days ago
    expect(f.matches('2026-02-25')).toBe(true)  // 31 days ago
    expect(f.matches('2025-01-01')).toBe(true)
  })

  it('filters custom range with both bounds', () => {
    const f = useDateFilter(presets)
    f.preset.value = 'custom'
    f.customFrom.value = '2026-03-10'
    f.customTo.value = '2026-03-20'

    expect(f.matches('2026-03-10')).toBe(true)  // from boundary
    expect(f.matches('2026-03-15')).toBe(true)  // inside
    expect(f.matches('2026-03-20')).toBe(true)  // to boundary
    expect(f.matches('2026-03-09')).toBe(false) // before
    expect(f.matches('2026-03-21')).toBe(false) // after
  })

  it('filters custom range with only from', () => {
    const f = useDateFilter(presets)
    f.preset.value = 'custom'
    f.customFrom.value = '2026-03-15'

    expect(f.matches('2026-03-15')).toBe(true)
    expect(f.matches('2026-03-28')).toBe(true)
    expect(f.matches('2026-03-14')).toBe(false)
  })

  it('filters custom range with only to', () => {
    const f = useDateFilter(presets)
    f.preset.value = 'custom'
    f.customTo.value = '2026-03-15'

    expect(f.matches('2026-03-15')).toBe(true)
    expect(f.matches('2026-03-01')).toBe(true)
    expect(f.matches('2026-03-16')).toBe(false)
  })

  it('clears custom dates when switching to a preset', async () => {
    const f = useDateFilter(presets)
    f.preset.value = 'custom'
    f.customFrom.value = '2026-03-01'
    f.customTo.value = '2026-03-15'

    f.preset.value = '7'
    await nextTick()
    expect(f.customFrom.value).toBe('')
    expect(f.customTo.value).toBe('')
  })

  it('applyCustomRange sets preset to custom and returns completion status', () => {
    const f = useDateFilter(presets)
    f.customFrom.value = '2026-03-01'

    expect(f.applyCustomRange()).toBe(false) // only one date
    expect(f.preset.value).toBe('custom')

    f.customTo.value = '2026-03-15'
    expect(f.applyCustomRange()).toBe(true) // both dates
  })

  it('label shows formatted range', () => {
    const f = useDateFilter(presets)

    // No preset — no label override
    expect(f.label.value).toBeUndefined()

    // Preset selected — no label override
    f.preset.value = '7'
    expect(f.label.value).toBeUndefined()

    // Custom with no dates
    f.preset.value = 'custom'
    expect(f.label.value).toBe('Custom range')

    // Custom with from only
    f.customFrom.value = '2026-03-01'
    expect(f.label.value).toMatch(/From/)

    // Custom with both
    f.customTo.value = '2026-03-15'
    expect(f.label.value).toMatch(/–/)
  })

  it('active reflects whether a filter is set', () => {
    const f = useDateFilter(presets)
    expect(f.active.value).toBe(false)
    f.preset.value = '7'
    expect(f.active.value).toBe(true)
  })

  it('clear resets everything', () => {
    const f = useDateFilter(presets)
    f.preset.value = 'custom'
    f.customFrom.value = '2026-03-01'
    f.customTo.value = '2026-03-15'

    f.clear()
    expect(f.preset.value).toBe('')
    expect(f.customFrom.value).toBe('')
    expect(f.customTo.value).toBe('')
    expect(f.active.value).toBe(false)
  })
})
