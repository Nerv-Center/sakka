import { ref, computed, watch, type Ref } from 'vue'
import { getSettings, updateSettings } from '@/api/client'
import type { BgEffect } from '@/components/theme/BackgroundPanel.vue'
import type { DecorationLayer } from '@/types/decoration'
import { VAR_GROUPS } from '@/utils/css-vars'
import type { VarGroup } from '@/utils/css-vars'

export type PageScope = 'site' | 'homepage' | 'posts' | 'login' | 'invitation'

export const PAGE_SCOPE_OPTIONS = [
  { label: 'All pages (site-wide)', value: 'site', icon: 'i-carbon-earth' },
  { label: 'Homepage', value: 'homepage', icon: 'i-carbon-home' },
  { label: 'Posts', value: 'posts', icon: 'i-carbon-document' },
  { label: 'Login / Register', value: 'login', icon: 'i-carbon-locked' },
  { label: 'Invitation landing', value: 'invitation', icon: 'i-carbon-send-alt' },
] as const

const DEFAULT_BG_EFFECT: BgEffect = {
  effect: 'none',
  stars: 600,
  drift: 'left',
  speed: 'normal',
  shooting: true,
  parallax: true,
}

const AUTH_SCOPES = new Set<PageScope>(['login', 'invitation'])

/**
 * Manages per-page scope selection, background effects, card style, and
 * decoration layers. Handles loading/saving these settings from/to the DB.
 */
export function useThemePageScope(
  fixtureRef: Ref<{ activeTab: string } | null>,
) {
  const pageScope = ref<PageScope>('site')

  // --- Card style (auth pages) ---
  const cardStyle = ref('glass-default')
  const cardStyleOriginal = ref('glass-default')

  const isAuthScope = computed(() => AUTH_SCOPES.has(pageScope.value))

  // --- Background effect (per-page) ---
  const pageBgEffects = ref<Record<PageScope, BgEffect>>({
    site: { ...DEFAULT_BG_EFFECT },
    homepage: { ...DEFAULT_BG_EFFECT },
    posts: { ...DEFAULT_BG_EFFECT },
    login: { ...DEFAULT_BG_EFFECT },
    invitation: { ...DEFAULT_BG_EFFECT },
  })
  const pageBgEffectsOriginal = ref('')

  /** The bg effect for the currently selected page scope */
  const bgEffect = computed({
    get: () => pageBgEffects.value[pageScope.value],
    set: (v: BgEffect) => {
      pageBgEffects.value = { ...pageBgEffects.value, [pageScope.value]: v }
    },
  })

  const isBgDirty = computed(() =>
    JSON.stringify(pageBgEffects.value) !== pageBgEffectsOriginal.value
    || cardStyle.value !== cardStyleOriginal.value,
  )

  /** The bg effect to pass to FixturePreview -- page-specific or site-wide fallback, with target injected */
  const activeBgEffectForPreview = computed(() => {
    const eff = bgEffect.value
    if (eff.effect !== 'none') return { ...eff, target: 'body' }
    const siteEff = pageBgEffects.value.site
    if (siteEff.effect !== 'none') return { ...siteEff, target: 'body' }
    return null
  })

  const pageOverrideIndicators = computed(() => {
    const e = pageBgEffects.value
    return {
      site: e.site.effect !== 'none',
      homepage: e.homepage.effect !== 'none',
      posts: e.posts.effect !== 'none',
      login: e.login.effect !== 'none',
      invitation: e.invitation.effect !== 'none',
    }
  })

  // --- Decoration layers (stored in DB as JSON, not CSS vars) ---
  const decoLayers = ref<DecorationLayer[]>([])
  const decoLayersOriginal = ref('[]')

  const isDecoDirty = computed(() =>
    JSON.stringify(decoLayers.value) !== decoLayersOriginal.value,
  )

  // --- Scope-based filtering ---

  /** Hide irrelevant groups for auth page scopes */
  const visibleGroups = computed<VarGroup[]>(() => {
    if (AUTH_SCOPES.has(pageScope.value)) {
      return VAR_GROUPS.filter(g => !['header', 'footer', 'decoration'].includes(g.key))
    }
    return VAR_GROUPS
  })

  /** Which preview tabs are visible based on page scope */
  const scopeAllowedTabs = computed<string[] | null>(() => {
    switch (pageScope.value) {
      case 'homepage': return ['home']
      case 'posts': return ['blog', 'wiki', 'space']
      case 'login': return ['login', 'register']
      case 'invitation': return ['invite']
      default: return null
    }
  })

  // Sync preview tab when page scope changes
  watch(pageScope, (scope) => {
    if (!fixtureRef.value) return
    if (scope === 'homepage' || scope === 'site') fixtureRef.value.activeTab = 'home'
    else if (scope === 'posts') fixtureRef.value.activeTab = 'blog'
    else if (scope === 'login') fixtureRef.value.activeTab = 'login'
    else if (scope === 'invitation') fixtureRef.value.activeTab = 'invite'
  })

  // Reverse sync: when user clicks a preview tab, update pageScope to match.
  // This prevents the common mistake of editing "Login" preview with scope
  // still set to "All pages", which would apply the effect site-wide.
  const TAB_TO_SCOPE: Record<string, PageScope> = {
    home: 'homepage',
    blog: 'posts',
    wiki: 'posts',
    space: 'posts',
    login: 'login',
    register: 'login',
    invite: 'invitation',
  }

  let suppressTabSync = false
  watch(pageScope, () => { suppressTabSync = true })

  function syncScopeFromTab(tab: string) {
    if (suppressTabSync) { suppressTabSync = false; return }
    const scope = TAB_TO_SCOPE[tab]
    if (scope && scope !== pageScope.value) pageScope.value = scope
  }

  // --- Load from DB ---
  async function loadFromSettings() {
    const settings = await getSettings()
    const rawPages = settings.runtime_settings['site.page_bg_effects']
    if (rawPages) {
      const parsed = JSON.parse(rawPages)
      for (const key of ['site', 'homepage', 'posts', 'login', 'invitation'] as PageScope[]) {
        if (parsed[key]) pageBgEffects.value[key] = { ...DEFAULT_BG_EFFECT, ...parsed[key] }
      }
    } else {
      // Legacy: migrate single homepage_bg_effect
      const rawLegacy = settings.runtime_settings['site.homepage_bg_effect']
      if (rawLegacy) {
        const parsed = JSON.parse(rawLegacy)
        pageBgEffects.value.homepage = { ...DEFAULT_BG_EFFECT, ...parsed }
      }
    }
    pageBgEffectsOriginal.value = JSON.stringify(pageBgEffects.value)

    // Load card style
    if (rawPages) {
      const parsed = JSON.parse(rawPages)
      if (parsed._cardStyle) {
        cardStyle.value = parsed._cardStyle
        cardStyleOriginal.value = parsed._cardStyle
      }
    }

    // Load decoration layers
    const rawDeco = settings.runtime_settings['site.decoration_layers']
    if (rawDeco) {
      try {
        decoLayers.value = JSON.parse(rawDeco)
      } catch { /* ignore malformed */ }
    }
    decoLayersOriginal.value = JSON.stringify(decoLayers.value)
  }

  // --- Save to DB ---
  async function saveIfDirty() {
    if (isBgDirty.value) {
      await updateSettings({
        page_bg_effects: JSON.stringify({ ...pageBgEffects.value, _cardStyle: cardStyle.value }),
      })
      pageBgEffectsOriginal.value = JSON.stringify(pageBgEffects.value)
      cardStyleOriginal.value = cardStyle.value
    }
    if (isDecoDirty.value) {
      await updateSettings({
        decoration_layers: JSON.stringify(decoLayers.value),
      })
      decoLayersOriginal.value = JSON.stringify(decoLayers.value)
    }
  }

  return {
    pageScope,
    cardStyle,
    isAuthScope,
    bgEffect,
    isBgDirty,
    isDecoDirty,
    activeBgEffectForPreview,
    pageOverrideIndicators,
    decoLayers,
    visibleGroups,
    scopeAllowedTabs,
    DEFAULT_BG_EFFECT,
    PAGE_SCOPE_OPTIONS,

    loadFromSettings,
    saveIfDirty,
    syncScopeFromTab,
  }
}
