import { describe, it, expect, vi, beforeEach } from 'vitest'

const putThemeBackground = vi.fn<(theme: string, value: unknown, scope: string) => Promise<unknown>>(
  async () => ({ saved: true, scope: 'default' }),
)
const getThemeBackground = vi.fn<() => Promise<{ value: unknown; override: unknown }>>(
  async () => ({ value: null, override: null }),
)
vi.mock('@/api/client', () => ({
  getThemeConfig: vi.fn(async () => null),
  setThemeConfig: vi.fn(async () => ({})),
  getThemeBackground: (...a: unknown[]) => Reflect.apply(getThemeBackground, null, a),
  putThemeBackground: (...a: unknown[]) => Reflect.apply(putThemeBackground, null, a),
  getThemeDecoration: vi.fn(async () => ({ value: null, override: null })),
  putThemeDecoration: vi.fn(async () => ({})),
}))

import { useThemePageScope, DEFAULT_BACKDROP, backdropHasMedia } from './useThemePageScope'

beforeEach(() => {
  putThemeBackground.mockClear()
  getThemeBackground.mockReset()
  getThemeBackground.mockResolvedValue({ value: null, override: null })
})

describe('useThemePageScope dirty tracking', () => {
  it('a freshly constructed, never-loaded composable is not dirty', () => {
    // Init-dirty bug: bgEffectOriginal started as '' while bgEffect stringifies
    // to the default blob, so isBgDirty was true from construction. A file-mode
    // editor that saved without loading would then send {} and wipe the row.
    const ps = useThemePageScope('vanilla-base')
    expect(ps.isBgDirty.value).toBe(false)
  })

  it('toggling a media-less backdrop on then off stays clean against a null baseline', async () => {
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default') // bg value is null -> backdrop baseline is null

    // Turn a never-configured backdrop on, then off, without ever adding media.
    ps.backdrop.value = { ...DEFAULT_BACKDROP, visible: true }
    ps.backdrop.value = { ...DEFAULT_BACKDROP, visible: false }
    expect(ps.isBgDirty.value).toBe(false)

    // Contrast: a hidden backdrop that HAS media is a real, persistable change.
    ps.backdrop.value = { ...DEFAULT_BACKDROP, image: 'x.png', visible: false }
    expect(ps.isBgDirty.value).toBe(true)
  })
})

describe('useThemePageScope backdrop', () => {
  it('saving with effect "none" keeps a stored backdrop (used to wipe it with {})', async () => {
    // Regression: the save path sent {} whenever the effect was 'none' - and
    // since the backdrop lives in the same blob, saving any background edit
    // silently destroyed a configured backdrop.
    getThemeBackground.mockResolvedValue({
      value: {
        effect: 'none',
        backdrop: { ...DEFAULT_BACKDROP, image: 'summer.png', mode: 'parallax' },
      },
      override: null,
    })
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default')

    expect(ps.backdrop.value?.image).toBe('summer.png')
    ps.backdrop.value = { ...ps.backdrop.value!, height: '70vh' } // any edit
    await ps.saveForScope('default')

    expect(putThemeBackground).toHaveBeenCalledTimes(1)
    const payload = putThemeBackground.mock.calls[0]![1] as Record<string, unknown>
    expect(payload.backdrop).toMatchObject({ image: 'summer.png', height: '70vh', mode: 'parallax' })
    expect(payload.effect).toBeUndefined() // effect 'none' still omits the effect fields
  })

  it('clearing both the effect and the backdrop sends the empty blob', async () => {
    getThemeBackground.mockResolvedValue({
      value: { effect: 'none', backdrop: { ...DEFAULT_BACKDROP, image: 'x.png' } },
      override: null,
    })
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default')

    ps.backdrop.value = null
    await ps.saveForScope('default')

    expect(putThemeBackground.mock.calls[0]![1]).toEqual({})
  })

  it('an invisible backdrop with media is still persisted (not dropped as {})', async () => {
    // Hiding a backdrop must NOT erase it: persistence and the engine's
    // emit-time usability filter are separate concerns. Only a truly absent
    // (null) backdrop is omitted from the payload.
    getThemeBackground.mockResolvedValue({ value: { effect: 'none' }, override: null })
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default')

    ps.backdrop.value = { ...DEFAULT_BACKDROP, image: 'x.png', visible: false }
    await ps.saveForScope('default')

    const payload = putThemeBackground.mock.calls[0]![1] as Record<string, unknown>
    const bd = payload.backdrop as Record<string, unknown> | undefined
    expect(bd).toBeDefined()
    expect(bd?.visible).toBe(false)
    expect(bd?.image).toBe('x.png')
  })

  it('hiding a loaded backdrop persists it with visible:false (keeps the media)', async () => {
    getThemeBackground.mockResolvedValue({
      value: { effect: 'none', backdrop: { image: 'summer.png', mode: 'parallax', visible: true } },
      override: null,
    })
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default')

    ps.backdrop.value = { ...ps.backdrop.value!, visible: false }
    await ps.saveForScope('default')

    const payload = putThemeBackground.mock.calls[0]![1] as Record<string, unknown>
    const bd = payload.backdrop as Record<string, unknown> | undefined
    expect(bd?.image).toBe('summer.png')
    expect(bd?.visible).toBe(false)
  })

  it('coerces backdrop fields on load (string opacity -> number)', async () => {
    getThemeBackground.mockResolvedValue({
      value: { effect: 'none', backdrop: { image: 'x.png', opacity: '50', visible: true } },
      override: null,
    })
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default')

    expect(ps.backdrop.value?.opacity).toBe(50)
    expect(typeof ps.backdrop.value?.opacity).toBe('number')
  })

  it('heals an out-of-grammar stored height on load so saves are not wedged', async () => {
    // Cross-boundary regression: the pre-validation panel could store any height
    // text (e.g. '100%'). A populated backdrop is now sent on every save and the
    // server rejects heights outside ^\d{1,4}(\.\d+)?(vh|px|rem)$, so a stale
    // value would 400 every background save (effect edits included). Load must
    // heal it to the default, mirroring the reader's 92vh fallback.
    getThemeBackground.mockResolvedValue({
      value: { effect: 'none', backdrop: { image: 'x.png', height: '100%', visible: true } },
      override: null,
    })
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default')
    expect(ps.backdrop.value?.height).toBe(DEFAULT_BACKDROP.height) // '92vh', not '100%'

    ps.backdrop.value = { ...ps.backdrop.value!, mode: 'parallax' } // unrelated edit
    await ps.saveForScope('default')
    const payload = putThemeBackground.mock.calls[0]![1] as Record<string, unknown>
    const bd = payload.backdrop as Record<string, unknown>
    expect(bd.height).toBe(DEFAULT_BACKDROP.height) // the payload carries a server-valid height
  })

  it('preserves unknown top-level blob keys across a save', async () => {
    // The reader consumes extra keys (e.g. `target`) that the editor does not
    // model. They must survive the recompose even when the effect is 'none'.
    getThemeBackground.mockResolvedValue({
      value: { effect: 'none', target: '.home', backdrop: { image: 'a.png', visible: true } },
      override: null,
    })
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default')

    ps.backdrop.value = { ...ps.backdrop.value!, height: '50vh' } // unrelated edit
    await ps.saveForScope('default')

    const payload = putThemeBackground.mock.calls[0]![1] as Record<string, unknown>
    expect(payload.target).toBe('.home')
  })
})

// ── Effect-aware background split ──
// The load must classify a stored blob's top-level keys against the union of
// EVERY effect's fields, not starfield's alone. Otherwise a non-starfield
// effect's params divert into the reader-only `bgExtras` bucket, where they
// display as defaults and get re-injected over the user's edits on save.
describe('useThemePageScope effect-aware background split', () => {
  it('surfaces a non-starfield effect\'s params on load and does not clobber an edit on save', async () => {
    getThemeBackground.mockResolvedValue({
      value: { effect: 'lava', speed: 8, chroma: 5, scheme: -1, customColor1: '#ff0000' },
      override: null,
    })
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default')

    // Lava's own params must land on bgEffect (what the controls bind to), not
    // silently divert into bgExtras where the UI would show the defaults.
    expect(ps.bgEffect.value.chroma).toBe(5)
    expect(ps.bgEffect.value.scheme).toBe(-1)
    expect(ps.bgEffect.value.customColor1).toBe('#ff0000')

    // Edit chroma and save: the payload must carry the edit, not a stale 5
    // re-injected from bgExtras.
    ps.bgEffect.value = { ...ps.bgEffect.value, chroma: 7 }
    await ps.saveForScope('default')

    const payload = putThemeBackground.mock.calls[0]![1] as Record<string, unknown>
    expect(payload.chroma).toBe(7)
    expect(payload.effect).toBe('lava')
  })

  it('collapses a cleared non-starfield override to {} (no phantom un-clearable row)', async () => {
    getThemeBackground.mockResolvedValue({
      value: { effect: 'lava', speed: 8, chroma: 5, scheme: -1, customColor1: '#ff0000' },
      override: null,
    })
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default')

    // What clearBgOverride does to the effect + backdrop halves. With the
    // effect-aware split the lava params no longer linger in bgExtras, so the
    // save drops the row rather than writing a phantom blob the banner would
    // still call "inheriting".
    ps.bgEffect.value = { ...ps.DEFAULT_BG_EFFECT }
    ps.backdrop.value = null
    await ps.saveForScope('default')

    expect(putThemeBackground.mock.calls[0]![1]).toEqual({})
  })

  it('routes an inherited-prototype key (toString) to bgExtras, never onto bgEffect', async () => {
    // Set.has classification (not the prototype-walking `k in`) keeps names that
    // exist on Object.prototype from being misfiled as effect fields.
    getThemeBackground.mockResolvedValue({
      value: { effect: 'none', toString: 'pwned' },
      override: null,
    })
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default')

    expect(Object.prototype.hasOwnProperty.call(ps.bgExtras.value, 'toString')).toBe(true)
    expect(Object.prototype.hasOwnProperty.call(ps.bgEffect.value, 'toString')).toBe(false)
  })
})

// ── Backdrop media gate ──
// Persistence, dirty-tracking and the override banner must agree: persist a
// backdrop iff it carries media (image or video), regardless of visibility. A
// media-less backdrop must never write a phantom row behind a lying banner.
describe('useThemePageScope backdrop media gate', () => {
  it('backdropHasMedia: media-less is not an override; any media (even hidden) is', () => {
    expect(backdropHasMedia(null)).toBe(false)
    expect(backdropHasMedia({ ...DEFAULT_BACKDROP, image: '', video: '' })).toBe(false)
    expect(backdropHasMedia({ ...DEFAULT_BACKDROP, image: 'x.png', visible: false })).toBe(true)
    expect(backdropHasMedia({ ...DEFAULT_BACKDROP, video: 'v.mp4', visible: false })).toBe(true)
  })

  it('removing a backdrop image (media-less but dirty) does not persist a phantom backdrop row', async () => {
    getThemeBackground.mockResolvedValue({
      value: { effect: 'none', backdrop: { image: 'x.png', visible: true } },
      override: null,
    })
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default')

    // Removing the image leaves a non-null but media-less backdrop that still
    // differs from the loaded baseline (so the save runs). It must NOT persist.
    ps.backdrop.value = { ...ps.backdrop.value!, image: '' }
    expect(ps.isBgDirty.value).toBe(true)
    await ps.saveForScope('default')

    expect(putThemeBackground.mock.calls[0]![1]).toEqual({})
  })

  it('persists a hidden backdrop that still carries media', async () => {
    getThemeBackground.mockResolvedValue({ value: { effect: 'none' }, override: null })
    const ps = useThemePageScope('vanilla-base')
    await ps.loadForScope('default')

    ps.backdrop.value = { ...DEFAULT_BACKDROP, image: 'x.png', visible: false }
    await ps.saveForScope('default')

    const payload = putThemeBackground.mock.calls[0]![1] as Record<string, unknown>
    const bd = payload.backdrop as Record<string, unknown> | undefined
    expect(bd?.image).toBe('x.png')
    expect(bd?.visible).toBe(false)
  })
})
