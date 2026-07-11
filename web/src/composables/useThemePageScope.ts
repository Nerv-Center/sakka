import { ref, computed } from 'vue'
import {
  getThemeConfig, setThemeConfig,
  getThemeBackground, putThemeBackground,
  getThemeDecoration, putThemeDecoration,
} from '@/api/client'
import type { ThemeScope } from '@/api/client'
import type { BgEffect } from '@/components/theme/BackgroundPanel.vue'
import { BG_EFFECT_FIELDS } from '@/components/theme/BgEffectControls.vue'
import type { DecorationLayer } from '@/types/decoration'
import { VAR_GROUPS } from '@/utils/css-vars'
import type { VarGroup } from '@/utils/css-vars'

/** The page-top artwork layer (image or looping video) that bleeds into the
 *  page background. Stored inside the same per-scope background blob as the
 *  effect; `null` = no backdrop configured. */
export interface BackdropConfig {
  image: string
  video: string
  height: string
  fade: 'none' | 'short' | 'medium' | 'long'
  mode: 'scroll' | 'parallax' | 'fixed'
  opacity: number
  visible: boolean
}

export const DEFAULT_BACKDROP: BackdropConfig = {
  image: '',
  video: '',
  height: '92vh',
  fade: 'medium',
  mode: 'scroll',
  opacity: 100,
  visible: true,
}

/** A backdrop produces DOM only when visible with media (mirrors the engine's
 *  emission rule) — anything else is treated as "not configured". */
export function backdropIsUsable(b: BackdropConfig | null): boolean {
  return !!b && b.visible !== false && (b.image !== '' || b.video !== '')
}

/** Coerce a raw (JSON-laundered) backdrop object into a well-typed
 *  `BackdropConfig`. Stored blobs can carry stringified numbers / enums (e.g.
 *  `opacity: "50"`); without this the string reaches the reader whose
 *  `typeof === 'number'` guards then fall back to defaults. */
export function normalizeBackdrop(raw: Record<string, unknown>): BackdropConfig {
  const asNumber = (v: unknown, fallback: number): number => {
    const n = typeof v === 'number' ? v : typeof v === 'string' ? Number(v) : NaN
    return Number.isFinite(n) ? n : fallback
  }
  const asString = (v: unknown, fallback: string): string =>
    typeof v === 'string' ? v : fallback
  // Heal an out-of-grammar stored height (e.g. a legacy '100%'/'92VH'/'0px' the
  // pre-validation panel committed) to the default, mirroring the reader's own
  // 92vh fallback. Without this, since a populated backdrop is now sent on every
  // save and the server rejects heights outside this grammar, a single stale
  // value would wedge ALL background saves for the scope (effect edits included).
  const asHeight = (v: unknown): string => {
    const s = typeof v === 'string' ? v : ''
    return /^\d{1,4}(\.\d+)?(vh|px|rem)$/.test(s) && parseFloat(s) > 0
      ? s
      : DEFAULT_BACKDROP.height
  }
  const asFade = (v: unknown): BackdropConfig['fade'] =>
    v === 'none' || v === 'short' || v === 'medium' || v === 'long' ? v : DEFAULT_BACKDROP.fade
  const asMode = (v: unknown): BackdropConfig['mode'] =>
    v === 'scroll' || v === 'parallax' || v === 'fixed' ? v : DEFAULT_BACKDROP.mode
  return {
    image: asString(raw.image, DEFAULT_BACKDROP.image),
    video: asString(raw.video, DEFAULT_BACKDROP.video),
    height: asHeight(raw.height),
    fade: asFade(raw.fade),
    mode: asMode(raw.mode),
    opacity: asNumber(raw.opacity, DEFAULT_BACKDROP.opacity),
    visible: typeof raw.visible === 'boolean' ? raw.visible : DEFAULT_BACKDROP.visible,
  }
}

/** A backdrop holds something persistable only when it carries media (an image
 *  or a video). Visibility is deliberately NOT part of this test — a hidden but
 *  *populated* backdrop is a real, persistable override that must still read
 *  dirty and must still persist (the engine's emit-time filter keeps it out of
 *  the runtime config on its own). This single predicate is the shared gate for
 *  persistence (`saveForScope`), dirty-tracking (`backdropForDirty`), and the
 *  override banner (FileThemeEditor's `isBgOverridden`), so all three agree on
 *  what counts as a backdrop override: a media-less backdrop is nothing, and so
 *  never writes a phantom row that would shadow the inherited background behind
 *  a banner that still reads "inheriting". */
export function backdropHasMedia(b: BackdropConfig | null): boolean {
  return !!b && (b.image !== '' || b.video !== '')
}

/** Normalized form used only for dirty-tracking: a backdrop that carries no
 *  media holds nothing persistable, so it compares equal to `null`. */
function backdropForDirty(b: BackdropConfig | null): BackdropConfig | null {
  return backdropHasMedia(b) ? b : null
}

export const DEFAULT_BG_EFFECT: BgEffect = {
  effect: 'none',
  stars: 600,
  drift: 'left',
  speed: 'normal',
  shooting: true,
  parallax: true,
}

/**
 * Per-scope background effect, decoration layers, and card style for the theme
 * editor. Background and decoration are now stored per unified scope
 * (`default` / `homepage` / `space.<slug>`) via the dedicated backend
 * endpoints. Card style is auth-form chrome (login/invitation page) and stays
 * on the legacy `theme-configs style/bg_effects` path.
 */
export function useThemePageScope(
  themeSlug?: string,
) {
  // --- Background effect (single value for the current scope) ---
  const bgEffect = ref<BgEffect>({ ...DEFAULT_BG_EFFECT })
  const bgEffectOriginal = ref(JSON.stringify(DEFAULT_BG_EFFECT))

  // Unknown top-level blob keys (not effect fields, not the backdrop) that the
  // reader consumes but the editor does not model — retained verbatim so they
  // survive the load -> save recompose regardless of the effect value.
  const bgExtras = ref<Record<string, unknown>>({})

  // --- Backdrop (page-top artwork; lives in the same blob as the effect) ---
  const backdrop = ref<BackdropConfig | null>(null)
  const backdropOriginal = ref('null')

  const isBgDirty = computed(() =>
    JSON.stringify(bgEffect.value) !== bgEffectOriginal.value
      || JSON.stringify(backdropForDirty(backdrop.value)) !== backdropOriginal.value,
  )

  // --- Decoration layers (list for the current scope) ---
  const decoLayers = ref<DecorationLayer[]>([])
  const decoLayersOriginal = ref('[]')

  const isDecoDirty = computed(() =>
    JSON.stringify(decoLayers.value) !== decoLayersOriginal.value,
  )

  // --- Card style (auth-form chrome; stays on the legacy config path) ---
  const cardStyle = ref('glass-default')
  const cardStyleOriginal = ref('glass-default')

  // --- Groups (all pages use the same group set on the unified axis) ---
  const visibleGroups = computed<VarGroup[]>(() => VAR_GROUPS)

  // --- Load bg+deco for a unified scope ---
  async function loadForScope(scope: ThemeScope) {
    const [bgRes, decoRes] = await Promise.all([
      getThemeBackground(themeSlug ?? '', scope),
      getThemeDecoration(themeSlug ?? '', scope),
    ])

    if (bgRes.value && typeof bgRes.value === 'object') {
      // The blob carries the effect fields, the backdrop object, AND any
      // reader-only extras — split all three so no surface clobbers another.
      const { backdrop: rawBackdrop, ...rest } = bgRes.value as Record<string, unknown>
      // Classify each top-level key against the union of EVERY effect's fields
      // (the single source of truth `BG_EFFECT_FIELDS`), not starfield's alone —
      // otherwise a non-starfield effect's params (lava chroma/scheme, sky
      // clouds, …) misroute into `bgExtras`, where the controls can't see them
      // (they display the defaults) and the save re-injects the stale value over
      // the user's edit. `Set.has` (not the prototype-walking `k in`) also keeps
      // inherited names like `toString` from being misclassified as fields.
      const effectFields: Record<string, unknown> = {}
      const extras: Record<string, unknown> = {}
      for (const [k, v] of Object.entries(rest)) {
        if (BG_EFFECT_FIELDS.has(k)) effectFields[k] = v
        else extras[k] = v
      }
      bgEffect.value = { ...DEFAULT_BG_EFFECT, ...effectFields }
      bgExtras.value = extras
      backdrop.value = rawBackdrop && typeof rawBackdrop === 'object'
        ? normalizeBackdrop(rawBackdrop as Record<string, unknown>)
        : null
    } else {
      bgEffect.value = { ...DEFAULT_BG_EFFECT }
      bgExtras.value = {}
      backdrop.value = null
    }
    bgEffectOriginal.value = JSON.stringify(bgEffect.value)
    backdropOriginal.value = JSON.stringify(backdropForDirty(backdrop.value))

    if (Array.isArray(decoRes.value)) {
      decoLayers.value = decoRes.value as DecorationLayer[]
    } else {
      decoLayers.value = []
    }
    decoLayersOriginal.value = JSON.stringify(decoLayers.value)
  }

  // --- Save bg+deco for a unified scope ---
  async function saveForScope(scope: ThemeScope) {
    if (isBgDirty.value) {
      // Compose the blob from every surface: the effect fields, the retained
      // reader-only extras, and the backdrop. An effect of 'none' contributes
      // no effect fields (the row is dropped when nothing else remains).
      // Start from the reader-only extras (unknown keys the editor preserves
      // verbatim), then overlay the effect fields so an edited param always wins
      // over any stale extra. An effect of 'none' contributes no effect fields.
      // With the effect-aware load-split above, a pure effect leaves `bgExtras`
      // empty, so clearing the effect collapses the blob toward {}.
      const payload: Record<string, unknown> = { ...bgExtras.value }
      if (bgEffect.value.effect !== 'none') {
        Object.assign(payload, bgEffect.value)
      }
      // Persist the backdrop only when it carries media. A hidden-but-populated
      // backdrop still has media and must persist (the engine's emit-time filter
      // keeps it out of the runtime config on its own); a media-less one must NOT
      // write a phantom row that shadows the inherited background while the banner
      // reads "inheriting". An otherwise-empty blob then collapses to {} and the
      // server drops the row.
      if (backdropHasMedia(backdrop.value)) {
        payload.backdrop = backdrop.value
      }
      await putThemeBackground(themeSlug ?? '', payload, scope)
      bgEffectOriginal.value = JSON.stringify(bgEffect.value)
      backdropOriginal.value = JSON.stringify(backdropForDirty(backdrop.value))
    }
    if (isDecoDirty.value) {
      await putThemeDecoration(themeSlug ?? '', decoLayers.value, scope)
      decoLayersOriginal.value = JSON.stringify(decoLayers.value)
    }
    if (cardStyle.value !== cardStyleOriginal.value) {
      await _saveCardStyle()
    }
  }

  // --- Card style: load from legacy bg_effects blob ---
  async function loadCardStyle() {
    try {
      const raw = await getThemeConfig('style', 'bg_effects', themeSlug) as Record<string, unknown> | null
      if (raw && typeof raw._cardStyle === 'string') {
        cardStyle.value = raw._cardStyle
        cardStyleOriginal.value = raw._cardStyle
      }
    } catch {
      // Non-critical; keep defaults
    }
  }

  async function _saveCardStyle() {
    // Read the existing blob, patch only _cardStyle, write it back.
    // This preserves any other fields that may live in the blob.
    let raw: Record<string, unknown> = {}
    try {
      const existing = await getThemeConfig('style', 'bg_effects', themeSlug) as Record<string, unknown> | null
      if (existing && typeof existing === 'object') raw = existing
    } catch { /* ignore */ }
    raw._cardStyle = cardStyle.value
    await setThemeConfig('style', 'bg_effects', raw, themeSlug)
    cardStyleOriginal.value = cardStyle.value
  }

  return {
    bgEffect,
    bgExtras,
    backdrop,
    isBgDirty,
    isDecoDirty,
    decoLayers,
    cardStyle,
    visibleGroups,
    DEFAULT_BG_EFFECT,

    loadForScope,
    saveForScope,
    loadCardStyle,
  }
}
