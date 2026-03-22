import { describe, it, expect } from 'vitest'
import type { ReferencePoint } from './RangeSlider.vue'

/**
 * Replicates the snap logic from RangeSlider.
 * Given a raw slider value, return the snapped value if within threshold.
 */
function applySnap(raw: number, snaps: number[], step: number, snapThreshold: number): number {
  if (snaps.length === 0) return raw
  const threshold = snapThreshold * step
  for (const snap of snaps) {
    if (Math.abs(raw - snap) <= threshold) return snap
  }
  return raw
}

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

describe('RangeSlider snap logic', () => {
  it('returns raw value when no snaps', () => {
    expect(applySnap(42, [], 1, 3)).toBe(42)
  })

  it('snaps to nearest point within threshold', () => {
    const snaps = [0, 25, 50, 75, 100]
    expect(applySnap(24, snaps, 1, 3)).toBe(25)
    expect(applySnap(26, snaps, 1, 3)).toBe(25)
    expect(applySnap(23, snaps, 1, 3)).toBe(25)
  })

  it('does not snap outside threshold', () => {
    const snaps = [0, 50, 100]
    expect(applySnap(30, snaps, 1, 3)).toBe(30) // 20 away from 50
    expect(applySnap(45, snaps, 1, 3)).toBe(45) // 5 away, but threshold is 3
  })

  it('respects step-based threshold', () => {
    const snaps = [1, 2, 3]
    // step=0.05, threshold=3 → 3 * 0.05 = 0.15
    expect(applySnap(0.9, snaps, 0.05, 3)).toBe(1)   // 1 - 0.9 = 0.1 < 0.15 → snaps to 1
    expect(applySnap(0.8, snaps, 0.05, 3)).toBe(0.8)  // 1 - 0.8 = 0.2 > 0.15 → no snap
  })

  it('snaps to first matching point', () => {
    // If two snaps are within threshold, snaps to the first one in array
    const snaps = [10, 12]
    expect(applySnap(11, snaps, 1, 3)).toBe(10)
  })

  it('snaps to exact values', () => {
    const snaps = [0, 90, 180, -90]
    expect(applySnap(0, snaps, 1, 3)).toBe(0)
    expect(applySnap(90, snaps, 1, 3)).toBe(90)
    expect(applySnap(-90, snaps, 1, 3)).toBe(-90)
  })

  it('handles negative snap points', () => {
    const snaps = [-90, 0, 90]
    expect(applySnap(-88, snaps, 1, 3)).toBe(-90)
    expect(applySnap(-92, snaps, 1, 3)).toBe(-90)
  })
})

describe('RangeSlider reference bars', () => {
  const screens: ReferencePoint[] = [
    { label: 'Mobile', value: 375 },
    { label: 'Tablet', value: 768 },
    { label: '1080p', value: 1920 },
  ]

  it('calculates percentages correctly', () => {
    const bars = calcRefBars(768, screens)
    expect(bars[0].percent).toBe(205)  // 768/375 = 204.8 → 205
    expect(bars[1].percent).toBe(100)  // 768/768 = 100
    expect(bars[2].percent).toBe(40)   // 768/1920 = 40
  })

  it('marks overflow when value exceeds reference', () => {
    const bars = calcRefBars(768, screens)
    expect(bars[0].overflow).toBe(true)   // 768 > 375
    expect(bars[1].overflow).toBe(false)  // 768 = 768, not >
    expect(bars[2].overflow).toBe(false)  // 768 < 1920
  })

  it('applies toPx conversion', () => {
    // 48rem → 768px at 16px/rem
    const bars = calcRefBars(48, screens, v => v * 16)
    expect(bars[1].percent).toBe(100) // 768px / 768 = 100%
  })

  it('works with non-screen references', () => {
    const timing: ReferencePoint[] = [
      { label: 'Instant', value: 100 },
      { label: 'Smooth', value: 400 },
    ]
    const bars = calcRefBars(300, timing)
    expect(bars[0].percent).toBe(300)  // 300/100
    expect(bars[1].percent).toBe(75)   // 300/400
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
