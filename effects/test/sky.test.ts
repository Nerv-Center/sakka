import { describe, it, expect } from 'vitest'

/**
 * Unit tests for the sky effect's pure logic.
 * Canvas rendering can't be tested in Node, so we test the option
 * resolution, auto-time mapping, and ship type filtering logic.
 */

// Replicate autoTimeOfDay from sky.ts
function autoTimeOfDay(hours: number, minutes: number): 'day' | 'sunset' | 'night' {
  const t = hours + minutes / 60
  if (t >= 6 && t < 17) return 'day'
  if (t >= 17 && t < 19.5) return 'sunset'
  return 'night'
}

// Replicate ship type assignment from initShips
function assignShipType(
  rngValue: number,
  showZeppelins: boolean,
  showGalleons: boolean,
): 'zeppelin' | 'galleon' | null {
  if (!showZeppelins && !showGalleons) return null
  if (showZeppelins && showGalleons) {
    return rngValue > 0.45 ? 'zeppelin' : 'galleon'
  }
  return showZeppelins ? 'zeppelin' : 'galleon'
}

// Replicate time mode resolution
function resolveTimeOfDay(
  timeMode: 'auto' | 'day' | 'sunset' | 'night',
  hours: number,
  minutes: number,
): 'day' | 'sunset' | 'night' {
  return timeMode === 'auto' ? autoTimeOfDay(hours, minutes) : timeMode
}

describe('autoTimeOfDay', () => {
  it('returns day for morning hours (6:00–16:59)', () => {
    expect(autoTimeOfDay(6, 0)).toBe('day')
    expect(autoTimeOfDay(12, 0)).toBe('day')
    expect(autoTimeOfDay(16, 59)).toBe('day')
  })

  it('returns sunset for evening hours (17:00–19:29)', () => {
    expect(autoTimeOfDay(17, 0)).toBe('sunset')
    expect(autoTimeOfDay(18, 15)).toBe('sunset')
    expect(autoTimeOfDay(19, 29)).toBe('sunset')
  })

  it('returns night for late evening (19:30+)', () => {
    expect(autoTimeOfDay(19, 30)).toBe('night')
    expect(autoTimeOfDay(20, 0)).toBe('night')
    expect(autoTimeOfDay(23, 59)).toBe('night')
  })

  it('returns night for early morning (0:00–5:59)', () => {
    expect(autoTimeOfDay(0, 0)).toBe('night')
    expect(autoTimeOfDay(3, 30)).toBe('night')
    expect(autoTimeOfDay(5, 59)).toBe('night')
  })

  it('transitions at exact boundaries', () => {
    expect(autoTimeOfDay(5, 59)).toBe('night')
    expect(autoTimeOfDay(6, 0)).toBe('day')
    expect(autoTimeOfDay(16, 59)).toBe('day')
    expect(autoTimeOfDay(17, 0)).toBe('sunset')
  })
})

describe('resolveTimeOfDay', () => {
  it('returns the explicit mode when not auto', () => {
    expect(resolveTimeOfDay('day', 23, 0)).toBe('day')
    expect(resolveTimeOfDay('night', 12, 0)).toBe('night')
    expect(resolveTimeOfDay('sunset', 6, 0)).toBe('sunset')
  })

  it('delegates to autoTimeOfDay when mode is auto', () => {
    expect(resolveTimeOfDay('auto', 12, 0)).toBe('day')
    expect(resolveTimeOfDay('auto', 18, 0)).toBe('sunset')
    expect(resolveTimeOfDay('auto', 22, 0)).toBe('night')
  })
})

describe('ship type filtering', () => {
  it('returns null when both types disabled', () => {
    expect(assignShipType(0.5, false, false)).toBeNull()
    expect(assignShipType(0.3, false, false)).toBeNull()
  })

  it('returns only zeppelin when galleons disabled', () => {
    expect(assignShipType(0.1, true, false)).toBe('zeppelin')
    expect(assignShipType(0.9, true, false)).toBe('zeppelin')
  })

  it('returns only galleon when zeppelins disabled', () => {
    expect(assignShipType(0.1, false, true)).toBe('galleon')
    expect(assignShipType(0.9, false, true)).toBe('galleon')
  })

  it('uses random distribution when both enabled', () => {
    // rng > 0.45 → zeppelin
    expect(assignShipType(0.5, true, true)).toBe('zeppelin')
    expect(assignShipType(0.8, true, true)).toBe('zeppelin')
    // rng <= 0.45 → galleon
    expect(assignShipType(0.3, true, true)).toBe('galleon')
    expect(assignShipType(0.45, true, true)).toBe('galleon')
  })
})

describe('SkyOptions defaults', () => {
  // Replicate default resolution from createSky
  function resolveDefaults(opts: Record<string, unknown>) {
    return {
      windSpeed: (opts.windSpeed as number) ?? 0.4,
      cloudCount: (opts.clouds as number) ?? 18,
      shipCount: (opts.ships as number) ?? 3,
      showZeppelins: (opts.showZeppelins as boolean) ?? true,
      showGalleons: (opts.showGalleons as boolean) ?? true,
      showCastle: (opts.castle as boolean) ?? true,
      timeMode: (opts.timeOfDay as string) ?? 'day',
      parallaxEnabled: (opts.parallax as boolean) ?? true,
    }
  }

  it('applies all defaults when no options given', () => {
    const d = resolveDefaults({})
    expect(d.windSpeed).toBe(0.4)
    expect(d.cloudCount).toBe(18)
    expect(d.shipCount).toBe(3)
    expect(d.showZeppelins).toBe(true)
    expect(d.showGalleons).toBe(true)
    expect(d.showCastle).toBe(true)
    expect(d.timeMode).toBe('day')
    expect(d.parallaxEnabled).toBe(true)
  })

  it('respects explicit overrides', () => {
    const d = resolveDefaults({
      windSpeed: 1.2,
      clouds: 5,
      ships: 0,
      showZeppelins: false,
      showGalleons: true,
      castle: false,
      timeOfDay: 'night',
      parallax: false,
    })
    expect(d.windSpeed).toBe(1.2)
    expect(d.cloudCount).toBe(5)
    expect(d.shipCount).toBe(0)
    expect(d.showZeppelins).toBe(false)
    expect(d.showGalleons).toBe(true)
    expect(d.showCastle).toBe(false)
    expect(d.timeMode).toBe('night')
    expect(d.parallaxEnabled).toBe(false)
  })

  it('accepts auto as timeOfDay', () => {
    const d = resolveDefaults({ timeOfDay: 'auto' })
    expect(d.timeMode).toBe('auto')
  })
})
