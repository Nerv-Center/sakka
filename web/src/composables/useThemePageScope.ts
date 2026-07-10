import { ref, computed } from 'vue'
import {
  getThemeConfig, setThemeConfig,
  getThemeBackground, putThemeBackground,
  getThemeDecoration, putThemeDecoration,
} from '@/api/client'
import type { ThemeScope } from '@/api/client'
import type { BgEffect } from '@/components/theme/BackgroundPanel.vue'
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
  const bgEffectOriginal = ref('')

  // --- Backdrop (page-top artwork; lives in the same blob as the effect) ---
  const backdrop = ref<BackdropConfig | null>(null)
  const backdropOriginal = ref('null')

  const isBgDirty = computed(() =>
    JSON.stringify(bgEffect.value) !== bgEffectOriginal.value
      || JSON.stringify(backdrop.value) !== backdropOriginal.value,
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
      // The blob carries the effect fields AND the backdrop object — split
      // them so neither editor surface clobbers the other on save.
      const { backdrop: rawBackdrop, ...effectFields } = bgRes.value as Record<string, unknown>
      bgEffect.value = { ...DEFAULT_BG_EFFECT, ...effectFields }
      backdrop.value = rawBackdrop && typeof rawBackdrop === 'object'
        ? { ...DEFAULT_BACKDROP, ...(rawBackdrop as Partial<BackdropConfig>) }
        : null
    } else {
      bgEffect.value = { ...DEFAULT_BG_EFFECT }
      backdrop.value = null
    }
    bgEffectOriginal.value = JSON.stringify(bgEffect.value)
    backdropOriginal.value = JSON.stringify(backdrop.value)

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
      // Compose the blob from BOTH surfaces: the effect fields and the
      // backdrop. An effect of 'none' used to send {} — with a backdrop
      // stored in the same blob that silently wiped it.
      const effectPart: Record<string, unknown> =
        bgEffect.value.effect === 'none' ? {} : { ...bgEffect.value }
      const payload: Record<string, unknown> = { ...effectPart }
      if (backdropIsUsable(backdrop.value)) {
        payload.backdrop = backdrop.value
      }
      await putThemeBackground(themeSlug ?? '', payload, scope)
      bgEffectOriginal.value = JSON.stringify(bgEffect.value)
      backdropOriginal.value = JSON.stringify(backdrop.value)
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
