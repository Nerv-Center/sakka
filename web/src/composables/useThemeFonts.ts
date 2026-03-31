import { ref, computed, watch, type Ref } from 'vue'
import { listThemeFonts } from '@/api/client'
import type { FontFamily } from '@/api/types'

export interface FontOption {
  name: string
  slug: string
}

const FONT_DEFAULTS: FontOption[] = [
  { name: 'Default (Sans-serif)', slug: 'var(--font-sans)' },
  { name: 'Default (Serif)', slug: 'var(--font-serif)' },
  { name: 'Sans-serif', slug: 'sans-serif' },
  { name: 'Serif', slug: 'serif' },
  { name: 'Monospace', slug: 'monospace' },
  { name: 'System UI', slug: 'system-ui' },
]

/**
 * Manages font families for the theme editor: loading uploaded fonts,
 * injecting @font-face rules for admin previews, and providing font
 * options for the SearchSelect dropdown.
 */
export function useThemeFonts(
  themeSlug: string,
  currentFontVar: Ref<string>,
  updateCssVar: (name: string, value: string) => void,
) {
  const fontFamilies = ref<FontFamily[]>([])
  const fontPanelTab = ref<'select' | 'manage'>('select')

  async function loadFonts() {
    try {
      fontFamilies.value = await listThemeFonts(themeSlug)
    } catch {
      // Non-critical — font picker will just show no uploaded fonts
    }
  }

  const fontOptions = computed(() => {
    const uploaded = fontFamilies.value.map(f => ({
      name: f.family,
      slug: `"${f.family}", sans-serif`,
    }))
    return [...uploaded, ...FONT_DEFAULTS]
  })

  const currentFontValue = computed(() => currentFontVar.value)

  /** CSS font-family string for the preview element. Resolves var() references. */
  const previewFontCss = computed(() => {
    const val = currentFontValue.value
    if (val === 'var(--font-sans)') return '"Inter", -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif'
    if (val === 'var(--font-serif)') return 'Georgia, "Times New Roman", "Noto Serif", serif'
    return val
  })

  function selectFont(value: string) {
    updateCssVar('font-family', value)
  }

  /** Inject @font-face rules into the admin document so font previews render. */
  const injectedFonts = ref(new Set<string>())

  function ensureFontsLoaded() {
    for (const fam of fontFamilies.value) {
      if (injectedFonts.value.has(fam.family)) continue
      const file = fam.files.find(f => f.format === 'woff2') ?? fam.files[0]
      if (!file) continue
      const style = document.createElement('style')
      style.textContent = `@font-face {
  font-family: "${fam.family}";
  src: url("/static/themes/${themeSlug}/fonts/${file.filename}") format("${file.format}");
  font-weight: ${file.weight};
  font-display: swap;
}`
      document.head.appendChild(style)
      injectedFonts.value.add(fam.family)
    }
  }

  watch(fontFamilies, ensureFontsLoaded)

  return {
    fontFamilies,
    fontPanelTab,
    fontOptions,
    currentFontValue,
    previewFontCss,
    loadFonts,
    ensureFontsLoaded,
    selectFont,
  }
}
