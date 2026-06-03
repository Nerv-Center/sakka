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

  const isBgDirty = computed(() =>
    JSON.stringify(bgEffect.value) !== bgEffectOriginal.value,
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
      bgEffect.value = { ...DEFAULT_BG_EFFECT, ...(bgRes.value as Record<string, unknown>) }
    } else {
      bgEffect.value = { ...DEFAULT_BG_EFFECT }
    }
    bgEffectOriginal.value = JSON.stringify(bgEffect.value)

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
      // Send null/empty object to clear when effect is 'none'
      const payload = bgEffect.value.effect === 'none' ? {} : bgEffect.value
      await putThemeBackground(themeSlug ?? '', payload, scope)
      bgEffectOriginal.value = JSON.stringify(bgEffect.value)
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
