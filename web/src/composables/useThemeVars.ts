import { ref, computed, type Ref, type ComputedRef } from 'vue'
import { parseCssVars, classifyValue, replaceVarInBlock, varLabel, RANGE_META, VAR_GROUPS, KIND_OVERRIDES, ensureRequiredVars } from '@/utils/css-vars'
import type { BaseCssVar } from '@/utils/css-vars'
import { applySeedToCSS } from '@/utils/seed-palette'

/**
 * Manages CSS variable parsing, editing, and file content for the theme
 * editor. Handles light/dark mode var state, per-block updates, background
 * property helpers, seed palette generation, and dirty tracking.
 */
export function useThemeVars(
  isReadOnly: ComputedRef<boolean>,
  editMode: Ref<'light' | 'dark'>,
  previewRef: ComputedRef<HTMLIFrameElement | null>,
) {
  // --- Theme file state ---
  const fileContent = ref('')
  const originalContent = ref('')

  // --- Light / Dark mode var state ---
  const cssVarsLight = ref<BaseCssVar[]>([])
  const cssVarsDark = ref<BaseCssVar[]>([])
  const originalVarsLight = ref<Record<string, string>>({})
  const originalVarsDark = ref<Record<string, string>>({})

  const cssVars = computed(() =>
    editMode.value === 'light' ? cssVarsLight.value : cssVarsDark.value,
  )

  const originalVars = computed(() =>
    editMode.value === 'light' ? originalVarsLight.value : originalVarsDark.value,
  )

  // --- Parsing ---
  function reparseVars() {
    cssVarsLight.value = parseCssVars(fileContent.value, 'light')
    cssVarsDark.value = parseCssVars(fileContent.value, 'dark')
  }

  function snapshotOriginalVars() {
    originalVarsLight.value = Object.fromEntries(
      cssVarsLight.value.map(v => [v.name, v.value]),
    )
    originalVarsDark.value = Object.fromEntries(
      cssVarsDark.value.map(v => [v.name, v.value]),
    )
  }

  /** Load CSS content, migrating if needed, and parse vars. */
  function loadContent(css: string) {
    const migrated = ensureRequiredVars(css)
    fileContent.value = migrated
    originalContent.value = migrated
    reparseVars()
    snapshotOriginalVars()
  }

  /** Snapshot originals after a successful save. */
  function markSaved() {
    originalContent.value = fileContent.value
    snapshotOriginalVars()
  }

  // --- Update CSS var in file content ---
  function updateCssVar(name: string, newValue: string) {
    if (isReadOnly.value) return

    if (editMode.value === 'light') {
      fileContent.value = replaceVarInBlock(
        fileContent.value, /:root\s*\{[^}]+\}/, name, newValue,
      )
    } else {
      fileContent.value = replaceVarInBlock(
        fileContent.value, /\[data-theme="dark"\]\s*\{[^}]+\}/, name, newValue,
      )
      fileContent.value = replaceVarInBlock(
        fileContent.value, /:root:not\(\[data-theme="light"\]\)\s*\{[^}]+\}/, name, newValue,
      )
    }

    const v = cssVars.value.find(v => v.name === name)
    if (v) {
      v.value = newValue
      if (!(name in RANGE_META) && !(name in KIND_OVERRIDES)) {
        v.kind = classifyValue(newValue)
      }
    }

    injectCssVar(name, newValue)
  }

  /** Update bg-image in :root (shared across light/dark). */
  function updateBgImage(value: string) {
    if (isReadOnly.value) return
    fileContent.value = replaceVarInBlock(
      fileContent.value, /:root\s*\{[^}]+\}/, 'bg-image', value,
    )
    const v = cssVars.value.find(v => v.name === 'bg-image')
    if (v) v.value = value
    const other = editMode.value === 'light' ? cssVarsDark.value : cssVarsLight.value
    const ov = other.find(v => v.name === 'bg-image')
    if (ov) ov.value = value
    injectCssVar('bg-image', value)
  }

  /** Update a bg-* property in :root (shared across light/dark). */
  function updateBgProp(name: string, value: string) {
    if (isReadOnly.value) return
    fileContent.value = replaceVarInBlock(
      fileContent.value, /:root\s*\{[^}]+\}/, name, value,
    )
    const v = cssVars.value.find(v => v.name === name)
    if (v) v.value = value
    const other = editMode.value === 'light' ? cssVarsDark.value : cssVarsLight.value
    const ov = other.find(v => v.name === name)
    if (ov) ov.value = value
    injectCssVar(name, value)
  }

  // CSS var names (bare, no `--`) whose token value is a CSS string literal
  // consumed by `content:` (e.g. an ornament glyph). Populated in token mode.
  const cssStrings = ref<Set<string>>(new Set())

  // Quote + escape a cssString value for preview injection so the glyph renders
  // instead of breaking the `content` declaration; other vars inject verbatim.
  // The editor model stays raw — only the preview is quoted — so saves are clean.
  function previewValue(name: string, value: string): string {
    return cssStrings.value.has(name) ? `"${value.replace(/"/g, '\\"')}"` : value
  }

  // --- Inject a CSS var into the preview iframe ---
  function injectCssVar(name: string, value: string) {
    try {
      const doc = previewRef.value?.contentDocument
      doc?.documentElement.style.setProperty(`--${name}`, previewValue(name, value))
    } catch {
      // Cross-origin or iframe not ready
    }
  }

  /** Inject all current-mode vars into the preview. */
  function injectAllVars() {
    for (const v of cssVars.value) {
      injectCssVar(v.name, v.value)
    }
  }

  // --- Seed palette ---
  const seedColor = ref('#2563eb')
  const showSeedPicker = ref(false)

  function initSeedFromAccent() {
    const accent = cssVarsLight.value.find(v => v.name === 'accent')
    if (accent && /^#[0-9a-f]{3,8}$/i.test(accent.value)) {
      seedColor.value = accent.value
    }
  }

  function applySeed() {
    if (isReadOnly.value) return
    fileContent.value = applySeedToCSS(fileContent.value, seedColor.value)
    reparseVars()
    injectAllVars()
  }

  // --- Reset ---
  function resetAll(syncPreviewMode: () => void) {
    fileContent.value = originalContent.value
    reparseVars()
    syncPreviewMode()
    injectAllVars()
  }

  // --- Preview mode sync ---
  function syncPreviewMode() {
    try {
      const doc = previewRef.value?.contentDocument
      if (!doc) return
      if (editMode.value === 'dark') {
        doc.documentElement.setAttribute('data-theme', 'dark')
      } else {
        // Force explicit light rather than unsetting — otherwise the preview
        // falls through to the OS prefers-color-scheme:dark (dark --code-bg etc.)
        // while we inject light-mode vars, which reads as black-on-black code.
        doc.documentElement.setAttribute('data-theme', 'light')
      }
      for (const v of cssVars.value) {
        doc.documentElement.style.setProperty(`--${v.name}`, previewValue(v.name, v.value))
      }
    } catch {
      // Cross-origin or iframe not ready
    }
  }

  /** Resolve var(--x) references to actual color values from the current vars. */
  function resolveVarRef(value: string): string {
    const match = value.match(/^var\(--([^)]+)\)$/)
    if (!match) return value
    const resolved = cssVars.value.find(v => v.name === match[1])
    if (!resolved) return value
    return resolveVarRef(resolved.value)
  }

  // --- Background computed helpers ---
  function bgVar(name: string, fallback: string) {
    return computed(() => {
      const v = cssVars.value.find(v => v.name === name)
      return v?.value ?? fallback
    })
  }

  const currentBgColor = bgVar('bg', '#fafafa')
  const currentBgImage = bgVar('bg-image', 'none')
  const currentBgSize = bgVar('bg-size', 'cover')
  const currentBgPosition = bgVar('bg-position', 'center center')
  const currentBgRepeat = bgVar('bg-repeat', 'no-repeat')
  const currentBgAttachment = bgVar('bg-attachment', 'scroll')
  const currentBgOpacity = bgVar('bg-opacity', '1')
  const currentBgBlend = bgVar('bg-blend', 'normal')
  const currentBgFilm = bgVar('bg-film', 'none')
  const currentBgCrush = computed(() => {
    const v = cssVars.value.find(v => v.name === 'bg-crush')
    return parseInt(v?.value ?? '0', 10)
  })
  const currentContentBg = bgVar('content-bg', 'var(--bg)')
  const currentContentRadius = bgVar('content-radius', '0')

  const previewBgImage = computed(() => {
    const url = currentBgImage.value
    if (!url || url === 'none') return null
    return {
      url,
      size: currentBgSize.value,
      position: currentBgPosition.value,
      repeat: currentBgRepeat.value,
      attachment: currentBgAttachment.value,
      opacity: currentBgOpacity.value,
      blend: currentBgBlend.value,
    }
  })

  const currentFontVar = computed(() => {
    const v = cssVars.value.find(v => v.name === 'font-family')
    return v?.value ?? 'var(--font-sans)'
  })

  // --- Dirty tracking (CSS file only; bg effects handled separately) ---
  const isFileDirty = computed(() => fileContent.value !== originalContent.value)

  const hasDecoImage = computed(() => {
    const v = cssVarsLight.value.find(v => v.name === 'deco-image')
    return v ? v.value !== 'none' : false
  })

  // --- Active group vars filtering ---
  function activeGroupVars(activeGroup: string, filterText: string): BaseCssVar[] {
    const group = VAR_GROUPS.find(g => g.key === activeGroup)
    if (!group) return []
    const filter = filterText.toLowerCase()
    return group.vars
      .map(name => cssVars.value.find(v => v.name === name))
      .filter((v): v is BaseCssVar => !!v)
      .filter(v => v.kind !== 'font')
      .filter(v => !filter || v.name.includes(filter) || varLabel(v.name).toLowerCase().includes(filter))
  }

  return {
    fileContent,
    originalContent,
    cssVars,
    cssVarsLight,
    cssVarsDark,
    originalVars,

    loadContent,
    markSaved,
    reparseVars,
    updateCssVar,
    updateBgImage,
    updateBgProp,
    injectCssVar,
    injectAllVars,
    syncPreviewMode,
    cssStrings,
    resolveVarRef,

    seedColor,
    showSeedPicker,
    initSeedFromAccent,
    applySeed,
    resetAll,

    currentBgColor,
    currentBgImage,
    currentBgSize,
    currentBgPosition,
    currentBgRepeat,
    currentBgAttachment,
    currentBgOpacity,
    currentBgBlend,
    currentBgFilm,
    currentBgCrush,
    currentContentBg,
    currentContentRadius,
    previewBgImage,
    currentFontVar,

    isFileDirty,
    hasDecoImage,
    activeGroupVars,
  }
}
