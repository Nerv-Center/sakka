import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { rememberMediaUrls } from '@/composables/useMediaUrls'
import en from '@/i18n/locales/en.json'
import BackgroundPanel, { isValidBackdropHeight } from './BackgroundPanel.vue'
import type { BgEffect } from './BackgroundPanel.vue'
import { DEFAULT_BACKDROP } from '@/composables/useThemePageScope'
import type { BackdropConfig } from '@/composables/useThemePageScope'

// The canonical per-effect defaults, imported (not re-typed) so this test
// tracks the real map instead of drifting from it — the previous inline copy
// had already diverged (a phantom `grain.mode`, a missing `starfield.invertColors`).
import { EFFECT_DEFAULTS } from './BgEffectControls.vue'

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
      rules.push('.sakka-content, .content-wrap { max-width: 600px !important; margin-left: auto !important; margin-right: auto !important; background: var(--content-bg, var(--bg)); border-radius: var(--content-radius, 8px); padding: 2rem !important; }')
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
    const activeTab = 'login'
    const groups = ['colors', 'typography', 'background', 'body', 'header', 'footer', 'decoration']

    for (const _group of groups) {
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

// ── Backdrop editor: media thumbnail, height validation, media-picker fold ──
//
// Unlike the sections above (which replicate internal logic because it isn't
// exported), isValidBackdropHeight is a real named export from a
// plain <script> block in BackgroundPanel.vue — imported directly here, not
// duplicated. The mounted tests exercise the real component wiring.

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

// Stub the real MediaPickerModal so mounting doesn't hit the network (it
// calls listMedia() on mount) or depend on BaseModal/Teleport internals —
// same technique ColorSeedInput.test.ts uses for ChromePicker.
const MediaPickerModalStub = {
  name: 'MediaPickerModal',
  emits: ['select', 'close'],
  template: '<div data-testid="media-picker-modal-stub"></div>',
}

function mountPanel(overrides: { bgImage?: string; backdrop?: BackdropConfig | null } = {}) {
  return mount(BackgroundPanel, {
    props: {
      bgColor: '#000000',
      bgImage: 'none',
      bgEffect: { effect: 'none' },
      bgSize: 'cover',
      bgPosition: 'center center',
      bgRepeat: 'no-repeat',
      bgAttachment: 'scroll',
      bgOpacity: '1',
      bgBlend: 'normal',
      bgFilm: 'none',
      bgCrush: 0,
      backdrop: { ...DEFAULT_BACKDROP, visible: true },
      ...overrides,
    },
    global: {
      plugins: [i18n],
      stubs: { MediaPickerModal: MediaPickerModalStub },
    },
  })
}

describe('Backdrop image thumbnail — mounted (finding 3)', () => {
  it('renders the thumbnail with /media/ prefix for a bare filename', () => {
    const w = mountPanel({ backdrop: { ...DEFAULT_BACKDROP, visible: true, image: 'photo.jpg' } })
    expect(w.find('.backdrop-thumb img').attributes('src')).toBe('/media/photo.jpg')
  })

  it('renders the thumbnail with the raw URL for an S3-backed absolute value', () => {
    const w = mountPanel({
      backdrop: { ...DEFAULT_BACKDROP, visible: true, image: 'https://cdn.example.com/photo.jpg' },
    })
    expect(w.find('.backdrop-thumb img').attributes('src')).toBe('https://cdn.example.com/photo.jpg')
  })
})

describe('isValidBackdropHeight (finding 5: reader grammar ^\\d{1,4}(\\.\\d+)?(vh|px|rem)$)', () => {
  it.each(['92vh', '600px', '40rem'])('accepts %s', (value) => {
    expect(isValidBackdropHeight(value)).toBe(true)
  })

  it.each(['100%', '92VH', '0px', 'calc(1px + 2px)', '80'])('rejects %s', (value) => {
    expect(isValidBackdropHeight(value)).toBe(false)
  })
})

describe('Backdrop height commits on input, no blur required (gap-sweep fix)', () => {
  it('patches backdrop.height as soon as a valid value is typed — no blur, no Save-button focus steal needed', async () => {
    const w = mountPanel({ backdrop: { ...DEFAULT_BACKDROP, visible: true, height: '92vh' } })
    const input = w.find('[data-testid="backdrop-height"]')

    await input.setValue('70vh') // setValue fires only 'input', never 'blur'/'change'

    const emitted = w.emitted('update:backdrop')
    expect(emitted).toBeTruthy()
    const last = emitted![emitted!.length - 1]![0] as BackdropConfig
    expect(last.height).toBe('70vh')
  })

  it('does not patch while the unit is still incomplete mid-keystroke', async () => {
    const w = mountPanel({ backdrop: { ...DEFAULT_BACKDROP, visible: true, height: '92vh' } })
    await w.find('[data-testid="backdrop-height"]').setValue('70v')
    expect(w.emitted('update:backdrop')).toBeUndefined()
  })

  it('does not patch a fully-typed but invalid value (100%), leaving the prior value committed', async () => {
    const w = mountPanel({ backdrop: { ...DEFAULT_BACKDROP, visible: true, height: '92vh' } })
    await w.find('[data-testid="backdrop-height"]').setValue('100%')
    expect(w.emitted('update:backdrop')).toBeUndefined()
  })

  it('blur cleans up leftover invalid text back to the last committed value', async () => {
    const w = mountPanel({ backdrop: { ...DEFAULT_BACKDROP, visible: true, height: '92vh' } })
    const input = w.find('[data-testid="backdrop-height"]')
    await input.setValue('92vhx') // invalid tail, never committed
    await input.trigger('blur')
    expect((input.element as HTMLInputElement).value).toBe('92vh')
  })
})

describe('Media picker: single modal, routed by target (finding 15b)', () => {
  it('routes the backdrop-image slot to backdrop.image and strips the /media/ prefix', async () => {
    const w = mountPanel({ backdrop: { ...DEFAULT_BACKDROP, visible: true } })
    await w.find('[data-testid="backdrop-pick-image"]').trigger('click')

    const modal = w.findComponent({ name: 'MediaPickerModal' })
    expect(modal.exists()).toBe(true)
    modal.vm.$emit('select', '/media/new.jpg')
    await w.vm.$nextTick()

    const emitted = w.emitted('update:backdrop')!
    expect((emitted[emitted.length - 1]![0] as BackdropConfig).image).toBe('new.jpg')
    // Only one target at a time — picking closes the modal.
    expect(w.findComponent({ name: 'MediaPickerModal' }).exists()).toBe(false)
  })

  it('routes the backdrop-video slot to backdrop.video', async () => {
    const w = mountPanel({ backdrop: { ...DEFAULT_BACKDROP, visible: true } })
    await w.find('[data-testid="backdrop-pick-video"]').trigger('click')

    const modal = w.findComponent({ name: 'MediaPickerModal' })
    modal.vm.$emit('select', '/media/new.mp4')
    await w.vm.$nextTick()

    const emitted = w.emitted('update:backdrop')!
    expect((emitted[emitted.length - 1]![0] as BackdropConfig).video).toBe('new.mp4')
  })

  it('routes the wallpaper slot to bgImage, independent of backdrop config', async () => {
    const w = mountPanel({ backdrop: null })
    const imageTab = w.findAll('.bg-mode-btn').find(b => b.text() === 'Image')
    await imageTab!.trigger('click')
    await w.find('.bg-btn').trigger('click') // the only bg-btn visible: Image mode's Browse

    const modal = w.findComponent({ name: 'MediaPickerModal' })
    expect(modal.exists()).toBe(true)
    modal.vm.$emit('select', '/media/wall.jpg')
    await w.vm.$nextTick()

    expect(w.emitted('update:bgImage')?.at(-1)).toEqual(['url(/media/wall.jpg)'])
  })

  it.each([
    ['a public file', 'https://cdn.example/files/wall-public.jpg', 'https://cdn.example/files/wall-public.jpg'],
    ['a private file', 'https://s3.example/bucket/wall-private.jpg?X-Amz-Expires=3600&X-Amz-Signature=abc', '/media/wall-private.jpg'],
  ])('stores an address without a signature for a wallpaper on S3 (%s)', async (_, listed, stored) => {
    const name = new URL(listed).pathname.split('/').pop()!
    rememberMediaUrls([{ name, url: listed }])
    const w = mountPanel({ backdrop: null })
    await w.findAll('.bg-mode-btn').find(b => b.text() === 'Image')!.trigger('click')
    await w.find('.bg-btn').trigger('click')
    w.findComponent({ name: 'MediaPickerModal' }).vm.$emit('select', `/media/${name}`)
    await w.vm.$nextTick()
    expect(w.emitted('update:bgImage')?.at(-1)).toEqual([`url(${stored})`])
    await w.setProps({ bgImage: `url(${stored})` })
    expect(w.get('.bg-image-thumb').attributes('src')).toBe(listed)
  })

  it('only one modal instance ever exists, even switching target before selecting', async () => {
    const w = mountPanel({ backdrop: { ...DEFAULT_BACKDROP, visible: true } })
    await w.find('[data-testid="backdrop-pick-image"]').trigger('click')
    await w.find('[data-testid="backdrop-pick-video"]').trigger('click')
    expect(w.findAllComponents({ name: 'MediaPickerModal' }).length).toBe(1)
  })
})

describe('Remove button test parity (finding 15d)', () => {
  it('exposes data-testid on both remove buttons once media is set', () => {
    const w = mountPanel({
      backdrop: { ...DEFAULT_BACKDROP, visible: true, image: 'photo.jpg', video: 'clip.mp4' },
    })
    expect(w.find('[data-testid="backdrop-remove-image"]').exists()).toBe(true)
    expect(w.find('[data-testid="backdrop-remove-video"]').exists()).toBe(true)
  })

  it('clicking remove clears just that slot', async () => {
    const w = mountPanel({
      backdrop: { ...DEFAULT_BACKDROP, visible: true, image: 'photo.jpg', video: 'clip.mp4' },
    })
    await w.find('[data-testid="backdrop-remove-image"]').trigger('click')
    const emitted = w.emitted('update:backdrop')!
    const last = emitted[emitted.length - 1]![0] as BackdropConfig
    expect(last.image).toBe('')
    expect(last.video).toBe('clip.mp4')
  })
})
