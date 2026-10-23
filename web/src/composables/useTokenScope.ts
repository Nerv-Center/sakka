import { ref, computed } from 'vue'
import { listSpaces, getThemeAssignments, getSettings } from '@/api/client'
import type { ThemeScope } from '@/api/client'

/** An option for the token-scope selector (matches SearchSelect's label/value/icon keys). */
export interface TokenScopeOption {
  label: string
  value: ThemeScope
  icon: string
}

/** Hard-coded fallback when no `default` theme assignment exists (mirrors the engine). */
const FALLBACK_THEME = 'vanilla-base'

/** True for the scope strings the token endpoint accepts. */
export function isTokenScope(v: string): v is ThemeScope {
  return v === 'default' || v === 'homepage' || v.startsWith('space.')
}

/**
 * Token-customization scope for the theme editor: site-wide (`default`),
 * `homepage`, or a specific `space.<slug>`. Resolves which spaces actually
 * render with this theme (explicit assignment, else the site default) so the
 * selector only offers scopes where an override on *this* theme would render.
 *
 * It is theme-keyed on purpose: an override stored under `(theme, space.x)`
 * only takes effect while space `x` resolves to that theme.
 */
export function useTokenScope(themeSlug: string) {
  const scope = ref<ThemeScope>('default')
  const spaceOptions = ref<TokenScopeOption[]>([])
  const homepageUsesTheme = ref(false)

  async function loadScopes() {
    const [spaces, assignments, settings] = await Promise.all([listSpaces(), getThemeAssignments(), getSettings()])
    const assigned = new Map(assignments) // scope -> theme slug
    const defaultTheme = assigned.get('default') ?? FALLBACK_THEME
    // The homepage renders with the theme Settings, Appearance sets, which
    // the server resolves; it never reads a homepage assignment.
    homepageUsesTheme.value = settings.config.homepage_theme === themeSlug

    spaceOptions.value = spaces
      .filter(s => (s.theme ?? defaultTheme) === themeSlug)
      .map(s => ({ label: s.name, value: `space.${s.slug}` as ThemeScope, icon: 'i-carbon-cube' }))
  }

  /** Site-wide + (Homepage, when it uses this theme) + each space on this theme. */
  const options = computed<TokenScopeOption[]>(() => {
    const opts: TokenScopeOption[] = [
      { label: 'Site-wide', value: 'default', icon: 'i-carbon-earth' },
    ]
    if (homepageUsesTheme.value) {
      opts.push({ label: 'Homepage', value: 'homepage', icon: 'i-carbon-home' })
    }
    return [...opts, ...spaceOptions.value]
  })

  /** Accept a scope from elsewhere (e.g. a `?scope=` deep link), ignoring junk. */
  function setScope(v: string | null | undefined) {
    if (v && isTokenScope(v)) scope.value = v
  }

  const currentIcon = computed(
    () => options.value.find(o => o.value === scope.value)?.icon ?? 'i-carbon-earth',
  )

  return { scope, options, currentIcon, homepageUsesTheme, loadScopes, setScope }
}
