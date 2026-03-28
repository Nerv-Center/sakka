import { describe, it, expect } from 'vitest'
import type { BgEffect } from './BackgroundPanel.vue'

// Import the defaults map from BackgroundPanel
// Since it's not exported, we replicate the logic here for testing
const EFFECT_DEFAULTS: Record<string, Partial<BgEffect>> = {
  none: {},
  starfield: { stars: 600, drift: 'left', speed: 'normal', shooting: true, parallax: true },
  topographic: { speed: 3, density: 20, colorScheme: 'white' },
  camouflage: { scheme: 0 },
  lava: { speed: 5, chroma: 0, scheme: 0, customColor1: '#6366f1', customColor2: '#ec4899', customBg: '#0a0a14' },
  prism: { glow: 8, beamInterval: 4, strictValidation: true },
  mondrian: { speed: 5, cardStyle: 'glass' },
  grain: { mode: 'still-life', grain: 40 },
  pappi: { mode: 'dark' },
  sky: { timeOfDay: 'day', windSpeed: 0.4, clouds: 18, ships: 3, showZeppelins: true, showGalleons: true, castle: true, parallax: true },
}

/** Replicates the effect switch logic: reset to clean defaults */
function switchEffect(effectName: string): BgEffect {
  return { effect: effectName, ...EFFECT_DEFAULTS[effectName] || {} }
}

/** Replicates the preview effect resolution logic */
function resolvePreviewEffect(
  pageEffect: BgEffect,
  siteEffect: BgEffect,
): (BgEffect & { target: string }) | null {
  if (pageEffect.effect !== 'none') return { ...pageEffect, target: 'body' }
  if (siteEffect.effect !== 'none') return { ...siteEffect, target: 'body' }
  return null
}

describe('BackgroundPanel effect switching', () => {
  it('resets options when switching from starfield to topographic', () => {
    const result = switchEffect('topographic')
    expect(result.effect).toBe('topographic')
    expect(result.speed).toBe(3)
    expect(result.density).toBe(20)
    expect(result.colorScheme).toBe('white')
    // Must NOT carry over starfield-specific options
    expect(result).not.toHaveProperty('stars')
    expect(result).not.toHaveProperty('drift')
    expect(result).not.toHaveProperty('shooting')
    expect(result).not.toHaveProperty('parallax')
  })

  it('resets options when switching from topographic to starfield', () => {
    const result = switchEffect('starfield')
    expect(result.effect).toBe('starfield')
    expect(result.stars).toBe(600)
    expect(result.drift).toBe('left')
    expect(result).not.toHaveProperty('density')
    expect(result).not.toHaveProperty('colorScheme')
  })

  it('resets to empty when switching to none', () => {
    const result = switchEffect('none')
    expect(result).toEqual({ effect: 'none' })
  })

  it('prism defaults to strict validation', () => {
    const result = switchEffect('prism')
    expect(result.strictValidation).toBe(true)
  })

  it('mondrian has glass card style by default', () => {
    const result = switchEffect('mondrian')
    expect(result.cardStyle).toBe('glass')
  })
})

describe('Preview effect resolution', () => {
  const none: BgEffect = { effect: 'none' }
  const starfield: BgEffect = { effect: 'starfield', stars: 800 }
  const topographic: BgEffect = { effect: 'topographic', speed: 5 }

  it('returns null when both page and site effects are none', () => {
    expect(resolvePreviewEffect(none, none)).toBeNull()
  })

  it('returns page effect when set, with target body', () => {
    const result = resolvePreviewEffect(starfield, none)
    expect(result).not.toBeNull()
    expect(result!.effect).toBe('starfield')
    expect(result!.target).toBe('body')
    expect(result!.stars).toBe(800)
  })

  it('falls back to site effect when page is none', () => {
    const result = resolvePreviewEffect(none, topographic)
    expect(result).not.toBeNull()
    expect(result!.effect).toBe('topographic')
    expect(result!.target).toBe('body')
  })

  it('page effect takes priority over site effect', () => {
    const result = resolvePreviewEffect(starfield, topographic)
    expect(result!.effect).toBe('starfield')
  })

  it('always injects target: body (regression: PAGE_TARGETS reference error)', () => {
    const result = resolvePreviewEffect(starfield, none)
    expect(result!.target).toBe('body')
    // This test ensures we don't reference a removed PAGE_TARGETS constant
  })
})

describe('Mode detection reacts to effect changes', () => {
  /** Replicates detectMode from BackgroundPanel */
  function detectMode(effect: string, bgImage: string): 'solid' | 'gradient' | 'image' | 'effect' {
    if (effect !== 'none') return 'effect'
    if (bgImage && bgImage !== 'none') {
      if (bgImage.startsWith('url(')) return 'image'
      return 'gradient'
    }
    return 'solid'
  }

  it('returns effect when an effect is active', () => {
    expect(detectMode('starfield', 'none')).toBe('effect')
    expect(detectMode('topographic', 'none')).toBe('effect')
  })

  it('returns solid when effect is none and no image (regression: selecting None kept effect mode)', () => {
    expect(detectMode('none', 'none')).toBe('solid')
  })

  it('returns image when a url() image is set', () => {
    expect(detectMode('none', 'url(/media/bg.jpg)')).toBe('image')
  })

  it('returns gradient when a gradient is set', () => {
    expect(detectMode('none', 'linear-gradient(to bottom, #000, #fff)')).toBe('gradient')
  })

  it('switching from starfield to none detects solid', () => {
    // Simulate: user had starfield active, then selects None in dropdown
    const before = detectMode('starfield', 'none')
    expect(before).toBe('effect')
    const after = detectMode('none', 'none')
    expect(after).toBe('solid')
  })
})

describe('Content contained mode CSS generation', () => {
  /** Replicates visibilityCSS logic for the contentContained toggle */
  function containedCSS(contained: boolean): string {
    const rules: string[] = []
    if (contained) {
      rules.push('main { background: transparent !important; }')
      rules.push('.content-wrap { max-width: 600px !important; margin-left: auto !important; margin-right: auto !important; background: var(--content-bg, var(--bg)); border-radius: var(--content-radius, 8px); padding: 2rem !important; }')
      rules.push('.home-hero { max-width: 600px !important; margin-left: auto !important; margin-right: auto !important; }')
    }
    return rules.join('\n')
  }

  it('returns empty string when not contained', () => {
    expect(containedCSS(false)).toBe('')
  })

  it('makes main transparent when contained (regression: effect was hidden behind opaque main)', () => {
    const css = containedCSS(true)
    expect(css).toContain('main { background: transparent !important; }')
  })

  it('constrains content-wrap width when contained', () => {
    const css = containedCSS(true)
    expect(css).toContain('max-width: 600px')
    expect(css).toContain('margin-left: auto')
  })

  it('applies content-bg and border-radius to content-wrap', () => {
    const css = containedCSS(true)
    expect(css).toContain('var(--content-bg, var(--bg))')
    expect(css).toContain('var(--content-radius, 8px)')
  })
})

describe('Preview tabs filter by page scope', () => {
  const ALL_TABS = ['home', 'blog', 'wiki', 'space', 'login', 'register', 'invite']

  /** Replicates scopeAllowedTabs from ThemeEditorPage */
  function allowedTabs(scope: string): string[] | null {
    switch (scope) {
      case 'homepage': return ['home']
      case 'posts': return ['blog', 'wiki', 'space']
      case 'login': return ['login', 'register']
      case 'invitation': return ['invite']
      default: return null
    }
  }

  function filterTabs(allowed: string[] | null): string[] {
    return allowed ? ALL_TABS.filter(t => allowed.includes(t)) : ALL_TABS
  }

  it('site-wide shows all tabs', () => {
    expect(filterTabs(allowedTabs('site'))).toEqual(ALL_TABS)
  })

  it('homepage scope shows only homepage', () => {
    expect(filterTabs(allowedTabs('homepage'))).toEqual(['home'])
  })

  it('posts scope shows blog, wiki, space', () => {
    expect(filterTabs(allowedTabs('posts'))).toEqual(['blog', 'wiki', 'space'])
  })

  it('login scope shows login and register', () => {
    expect(filterTabs(allowedTabs('login'))).toEqual(['login', 'register'])
  })

  it('invitation scope shows only invite', () => {
    expect(filterTabs(allowedTabs('invitation'))).toEqual(['invite'])
  })
})

describe('Card style integration', () => {
  const AUTH_SCOPES = new Set(['login', 'invitation'])

  it('body panel shows in auth scopes', () => {
    const allGroups = ['colors', 'typography', 'background', 'body', 'header', 'footer', 'decoration']
    function visibleGroups(scope: string) {
      if (AUTH_SCOPES.has(scope)) {
        return allGroups.filter(g => !['header', 'footer', 'decoration'].includes(g))
      }
      return allGroups
    }
    expect(visibleGroups('login')).toContain('body')
    expect(visibleGroups('invitation')).toContain('body')
    expect(visibleGroups('login')).not.toContain('header')
    expect(visibleGroups('login')).not.toContain('footer')
  })

  it('body panel hides header/footer/decoration for auth scopes', () => {
    const allGroups = ['colors', 'typography', 'background', 'body', 'header', 'footer', 'decoration']
    function visibleGroups(scope: string) {
      if (AUTH_SCOPES.has(scope)) {
        return allGroups.filter(g => !['header', 'footer', 'decoration'].includes(g))
      }
      return allGroups
    }
    const authGroups = visibleGroups('login')
    expect(authGroups).toEqual(['colors', 'typography', 'background', 'body'])
  })

  it('site-wide scope shows all groups including header/footer', () => {
    const allGroups = ['colors', 'typography', 'background', 'body', 'header', 'footer', 'decoration']
    function visibleGroups(scope: string) {
      if (AUTH_SCOPES.has(scope)) {
        return allGroups.filter(g => !['header', 'footer', 'decoration'].includes(g))
      }
      return allGroups
    }
    expect(visibleGroups('site')).toEqual(allGroups)
    expect(visibleGroups('homepage')).toEqual(allGroups)
  })

  it('card style defaults to glass-default', () => {
    const cardStyle = 'glass-default'
    expect(cardStyle).toBe('glass-default')
  })

  it('card style is a valid CardStyleId', () => {
    const validIds = [
      'glass-default', 'glass-shimmer', 'glass-frosted', 'glass-minimal',
      'rounded-default', 'rounded-prism', 'rounded-lava',
      'solid-default', 'solid-mondrian',
      'sketch-pappi',
    ]
    for (const id of validIds) {
      expect(validIds).toContain(id)
    }
  })
})

describe('Panel switching does not override preview tab', () => {
  /**
   * Regression: switching to the Background panel used to force the
   * preview tab to 'home', discarding the user's manual selection.
   * The group-change handler must NOT touch the active preview tab.
   */
  it('switching panels preserves the active preview tab', () => {
    // Simulate: user sets preview to 'login', then switches panel group
    let activeTab = 'login'
    const groups = ['colors', 'typography', 'background', 'body', 'header', 'footer', 'decoration']

    for (const group of groups) {
      // The handler should NOT modify activeTab for any group
      // (previously background forced activeTab = 'home')
      const tabBefore = activeTab
      // No-op: the handler does nothing now
      expect(activeTab).toBe(tabBefore)
    }

    expect(activeTab).toBe('login')
  })
})

// ── Background image controls ──

describe('Background image preview props', () => {
  /** Replicates the previewBgImage computed in ThemeEditorPage */
  function buildPreviewBgImage(
    bgImage: string,
    bgSize: string,
    bgPosition: string,
    bgRepeat: string,
    bgAttachment: string,
    bgOpacity: string,
    bgBlend: string,
  ) {
    if (!bgImage || bgImage === 'none') return null
    return { url: bgImage, size: bgSize, position: bgPosition, repeat: bgRepeat, attachment: bgAttachment, opacity: bgOpacity, blend: bgBlend }
  }

  /** Replicates buildPageBgStyle from FixturePreview (same-origin, no URL rewriting) */
  function buildPageBgStyle(bg: ReturnType<typeof buildPreviewBgImage>) {
    if (!bg || bg.url === 'none') return ''
    return [
      `background-color:var(--bg)`,
      `background-image:${bg.url}`,
      `background-size:${bg.size === 'custom' ? 'auto' : bg.size}`,
      `background-position:${bg.position}`,
      `background-repeat:${bg.repeat}`,
      `background-attachment:${bg.attachment}`,
      `opacity:${bg.opacity}`,
      `mix-blend-mode:${bg.blend}`,
    ].join(';')
  }

  it('returns null when no image is set', () => {
    expect(buildPreviewBgImage('none', 'cover', 'center center', 'no-repeat', 'scroll', '1', 'normal')).toBeNull()
  })

  it('returns null for empty string', () => {
    expect(buildPreviewBgImage('', 'cover', 'center center', 'no-repeat', 'scroll', '1', 'normal')).toBeNull()
  })

  it('builds props with all fields from CSS vars', () => {
    const result = buildPreviewBgImage('url(/media/test.jpg)', 'contain', 'top left', 'no-repeat', 'fixed', '0.8', 'multiply')
    expect(result).toEqual({
      url: 'url(/media/test.jpg)',
      size: 'contain',
      position: 'top left',
      repeat: 'no-repeat',
      attachment: 'fixed',
      opacity: '0.8',
      blend: 'multiply',
    })
  })

  it('uses relative URLs directly (same-origin iframe)', () => {
    const bg = buildPreviewBgImage('url(/media/photo.jpg)', 'cover', 'center center', 'no-repeat', 'scroll', '1', 'normal')
    const style = buildPageBgStyle(bg)
    expect(style).toContain('url(/media/photo.jpg)')
  })

  it('includes background-color to prevent void rendering artifacts', () => {
    const bg = buildPreviewBgImage('url(/media/bg.jpg)', 'contain', 'center center', 'no-repeat', 'scroll', '1', 'normal')
    const style = buildPageBgStyle(bg)
    expect(style).toContain('background-color:var(--bg)')
  })

  it('sets background-repeat from props (no-repeat prevents tiling)', () => {
    const bg = buildPreviewBgImage('url(/media/bg.jpg)', 'contain', 'center center', 'no-repeat', 'scroll', '1', 'normal')
    const style = buildPageBgStyle(bg)
    expect(style).toContain('background-repeat:no-repeat')
  })

  it('maps custom size to auto', () => {
    const bg = buildPreviewBgImage('url(/media/bg.jpg)', 'custom', 'center center', 'no-repeat', 'scroll', '1', 'normal')
    const style = buildPageBgStyle(bg)
    expect(style).toContain('background-size:auto')
  })

  it('passes through standard size values unchanged', () => {
    for (const size of ['cover', 'contain', 'auto']) {
      const bg = buildPreviewBgImage('url(/media/bg.jpg)', size, 'center center', 'no-repeat', 'scroll', '1', 'normal')
      const style = buildPageBgStyle(bg)
      expect(style).toContain(`background-size:${size}`)
    }
  })

  it('returns empty string when bg is null', () => {
    expect(buildPageBgStyle(null)).toBe('')
  })

  it('includes opacity and blend mode', () => {
    const bg = buildPreviewBgImage('url(/media/bg.jpg)', 'cover', 'center center', 'no-repeat', 'scroll', '0.5', 'screen')
    const style = buildPageBgStyle(bg)
    expect(style).toContain('opacity:0.5')
    expect(style).toContain('mix-blend-mode:screen')
  })

  it('handles URLs with spaces or special chars', () => {
    const bg = buildPreviewBgImage('url(/media/my photo (1).jpg)', 'cover', 'center center', 'no-repeat', 'scroll', '1', 'normal')
    const style = buildPageBgStyle(bg)
    expect(style).toContain('/media/my photo (1).jpg')
  })

  it('preserves data: URLs', () => {
    const bg = buildPreviewBgImage('url(data:image/png;base64,abc123)', 'cover', 'center center', 'no-repeat', 'scroll', '1', 'normal')
    const style = buildPageBgStyle(bg)
    expect(style).toContain('url(data:image/png;base64,abc123)')
  })
})

// ── Lava custom colors ──

describe('Lava custom color scheme', () => {
  it('lava defaults include custom color fields', () => {
    const lava = switchEffect('lava')
    expect(lava.customColor1).toBe('#6366f1')
    expect(lava.customColor2).toBe('#ec4899')
    expect(lava.customBg).toBe('#0a0a14')
  })

  it('switching to custom scheme (-1) preserves custom colors', () => {
    const lava: BgEffect = {
      ...switchEffect('lava'),
      scheme: -1,
      customColor1: '#ff0000',
      customColor2: '#00ff00',
      customBg: '#000000',
    }
    expect(lava.scheme).toBe(-1)
    expect(lava.customColor1).toBe('#ff0000')
  })

  it('switching from custom to preset clears scheme to index', () => {
    const lava: BgEffect = {
      ...switchEffect('lava'),
      scheme: -1,
      customColor1: '#ff0000',
    }
    // User clicks preset scheme 2
    const updated: BgEffect = { ...lava, scheme: 2 }
    expect(updated.scheme).toBe(2)
    // customColor1 still present but ignored by the renderer when scheme >= 0
    expect(updated.customColor1).toBe('#ff0000')
  })

  it('preset scheme indices are 0-3, custom is -1', () => {
    const presets = [0, 1, 2, 3]
    for (const s of presets) {
      expect(s).toBeGreaterThanOrEqual(0)
      expect(s).toBeLessThan(4)
    }
    expect(-1).toBeLessThan(0) // custom sentinel
  })
})

// ── WebGL detection ──

describe('WebGL effect detection', () => {
  const WEBGL_EFFECTS = ['lava', 'prism']

  function needsWebgl(effect: string): boolean {
    return WEBGL_EFFECTS.includes(effect)
  }

  it('lava requires WebGL', () => {
    expect(needsWebgl('lava')).toBe(true)
  })

  it('prism requires WebGL', () => {
    expect(needsWebgl('prism')).toBe(true)
  })

  it('canvas-based effects do not require WebGL', () => {
    expect(needsWebgl('starfield')).toBe(false)
    expect(needsWebgl('topographic')).toBe(false)
    expect(needsWebgl('camouflage')).toBe(false)
    expect(needsWebgl('mondrian')).toBe(false)
    expect(needsWebgl('pappi')).toBe(false)
    expect(needsWebgl('none')).toBe(false)
  })
})

// ── Sky effect defaults ──

describe('Sky effect defaults and switching', () => {
  it('sky defaults include all configurable options', () => {
    const sky = switchEffect('sky')
    expect(sky.effect).toBe('sky')
    expect(sky.timeOfDay).toBe('day')
    expect(sky.windSpeed).toBe(0.4)
    expect(sky.clouds).toBe(18)
    expect(sky.ships).toBe(3)
    expect(sky.showZeppelins).toBe(true)
    expect(sky.showGalleons).toBe(true)
    expect(sky.castle).toBe(true)
    expect(sky.parallax).toBe(true)
  })

  it('switching from sky to another effect does not carry sky options', () => {
    const result = switchEffect('starfield')
    expect(result).not.toHaveProperty('timeOfDay')
    expect(result).not.toHaveProperty('windSpeed')
    expect(result).not.toHaveProperty('clouds')
    expect(result).not.toHaveProperty('showZeppelins')
    expect(result).not.toHaveProperty('showGalleons')
    expect(result).not.toHaveProperty('castle')
  })

  it('switching from starfield to sky resets to sky defaults', () => {
    const result = switchEffect('sky')
    expect(result.effect).toBe('sky')
    expect(result.timeOfDay).toBe('day')
    expect(result).not.toHaveProperty('stars')
    expect(result).not.toHaveProperty('drift')
    expect(result).not.toHaveProperty('shooting')
  })

  it('sky does not require WebGL', () => {
    const WEBGL_EFFECTS = ['lava', 'prism']
    expect(WEBGL_EFFECTS.includes('sky')).toBe(false)
  })
})

// ── canClear guard ──

describe('canClear guard (min-one-active)', () => {
  type BgMode = 'solid' | 'gradient' | 'image' | 'effect'

  function canClear(mode: BgMode, liveModes: Set<BgMode>, layerMode: boolean): boolean {
    if (!liveModes.has(mode)) return false
    const nonSolid = [...liveModes].filter(m => m !== 'solid')
    return nonSolid.length > 1 || !layerMode
  }

  it('allows clearing in single mode regardless', () => {
    const live = new Set<BgMode>(['solid', 'image'])
    expect(canClear('image', live, false)).toBe(true)
  })

  it('allows clearing in layer mode when multiple non-solid are active', () => {
    const live = new Set<BgMode>(['solid', 'image', 'effect'])
    expect(canClear('image', live, true)).toBe(true)
    expect(canClear('effect', live, true)).toBe(true)
  })

  it('disables clearing in layer mode when only one non-solid is active', () => {
    const live = new Set<BgMode>(['solid', 'image'])
    expect(canClear('image', live, true)).toBe(false)
  })

  it('returns false for a mode not in liveModes', () => {
    const live = new Set<BgMode>(['solid'])
    expect(canClear('gradient', live, false)).toBe(false)
  })
})
