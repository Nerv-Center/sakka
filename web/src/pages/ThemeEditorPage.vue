<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import {
  getThemeFile, updateThemeFile, triggerBuild, listThemeFonts,
  getSettings, updateSettings,
} from '@/api/client'
import type { FontFamily } from '@/api/types'
import { parseCssVars, classifyValue, colorToHex, replaceVarInBlock, varLabel, RANGE_META, VAR_GROUPS, KIND_OVERRIDES, ensureRequiredVars } from '@/utils/css-vars'
import type { BaseCssVar } from '@/utils/css-vars'
import { applySeedToCSS } from '@/utils/seed-palette'
import { useSaveState } from '@/composables/useSaveState'
import { usePageLoad } from '@/composables/usePageLoad'
import { useColorPicker } from '@/composables/useColorPicker'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import VarFieldList from '@/components/theme/VarFieldList.vue'
import FontManager from '@/components/theme/FontManager.vue'
import BackgroundPanel from '@/components/theme/BackgroundPanel.vue'
import type { BgEffect } from '@/components/theme/BackgroundPanel.vue'
import BodyPanel from '@/components/theme/BodyPanel.vue'
import DecorationPanel from '@/components/theme/DecorationPanel.vue'
import type { DecorationLayer } from '@/types/decoration'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import UiEditor from '@/components/ui/UiEditor.vue'
import FixturePreview from '@/components/ui/FixturePreview.vue'

const route = useRoute()
const router = useRouter()
const themeSlug = route.params.slug as string

// --- Read-only mode for the built-in default theme ---
const isReadOnly = computed(() => themeSlug === 'default')

// --- Shared state ---
const building = ref(false)
const { saving, saveStatus, error, save: doSave } = useSaveState()
const fixtureRef = ref<InstanceType<typeof FixturePreview> | null>(null)
const previewRef = computed(() => fixtureRef.value?.previewRef ?? null)

// --- Color picker (shared composable) ---
const { openPicker, togglePicker, handlePickerChange } = useColorPicker()
const pickerPosition = ref({ top: 0, left: 0 })

// --- Media picker ---
const mediaPickerVar = ref<string | null>(null)

// --- Font families ---
const fontFamilies = ref<FontFamily[]>([])
const fontPanelTab = ref<'select' | 'manage'>('select')

async function loadFonts() {
  try {
    fontFamilies.value = await listThemeFonts(themeSlug)
  } catch {
    // Non-critical — font picker will just show no uploaded fonts
  }
}

// --- Font options for SearchSelect ---
const FONT_DEFAULTS = [
  { name: 'Default (Sans-serif)', slug: 'var(--font-sans)' },
  { name: 'Default (Serif)', slug: 'var(--font-serif)' },
  { name: 'Sans-serif', slug: 'sans-serif' },
  { name: 'Serif', slug: 'serif' },
  { name: 'Monospace', slug: 'monospace' },
  { name: 'System UI', slug: 'system-ui' },
]

const fontOptions = computed(() => {
  const uploaded = fontFamilies.value.map(f => ({
    name: f.family,
    slug: `"${f.family}", sans-serif`,
  }))
  return [...uploaded, ...FONT_DEFAULTS]
})

const currentFontValue = computed(() => {
  const v = cssVars.value.find(v => v.name === 'font-family')
  return v?.value ?? 'var(--font-sans)'
})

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

function openPickerAt(name: string, event: MouseEvent) {
  if (isReadOnly.value) return
  const el = event.currentTarget as HTMLElement
  const rect = el.getBoundingClientRect()
  const pickerHeight = 230
  const fitsBelow = rect.bottom + pickerHeight + 8 < window.innerHeight
  pickerPosition.value = {
    top: fitsBelow ? rect.bottom + 4 : rect.top - pickerHeight - 4,
    left: rect.left,
  }
  togglePicker(name)
}

const pickerVar = computed(() => {
  if (!openPicker.value) return null
  return cssVars.value.find(v => v.name === openPicker.value) ?? null
})

/** Resolve var(--x) references to actual color values from the current vars. */
function resolveVarRef(value: string): string {
  const match = value.match(/^var\(--([^)]+)\)$/)
  if (!match) return value
  const resolved = cssVars.value.find(v => v.name === match[1])
  if (!resolved) return value
  // Recursively resolve in case of chained refs
  return resolveVarRef(resolved.value)
}

const pickerColor = computed(() => {
  if (!pickerVar.value) return '#000000'
  return colorToHex(resolveVarRef(pickerVar.value.value))
})

// --- Theme state ---
const fileContent = ref('')
const originalContent = ref('')

// --- Light / Dark mode editing ---
const editMode = ref<'light' | 'dark'>('light')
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

// --- Page scope for per-page overrides ---
type PageScope = 'site' | 'homepage' | 'posts' | 'login' | 'invitation'

const pageScope = ref<PageScope>('site')

const PAGE_SCOPE_OPTIONS = [
  { label: 'All pages (site-wide)', value: 'site', icon: 'i-carbon-earth' },
  { label: 'Homepage', value: 'homepage', icon: 'i-carbon-home' },
  { label: 'Posts', value: 'posts', icon: 'i-carbon-document' },
  { label: 'Login / Register', value: 'login', icon: 'i-carbon-locked' },
  { label: 'Invitation landing', value: 'invitation', icon: 'i-carbon-send-alt' },
]

// Sync preview tab when page scope changes
watch(pageScope, (scope) => {
  if (!fixtureRef.value) return
  if (scope === 'homepage' || scope === 'site') fixtureRef.value.activeTab = 'home'
  else if (scope === 'posts') fixtureRef.value.activeTab = 'blog'
  else if (scope === 'login') fixtureRef.value.activeTab = 'login'
  else if (scope === 'invitation') fixtureRef.value.activeTab = 'invite'
})

const AUTH_SCOPES = new Set(['login', 'invitation'])

/** Hide irrelevant groups for auth page scopes — keep Body for card styling */
const visibleGroups = computed(() => {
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
    default: return null // site-wide: show all
  }
})

// --- Card style (auth pages) ---
const cardStyle = ref('glass-default')
const cardStyleOriginal = ref('glass-default')

const isAuthScope = computed(() => AUTH_SCOPES.has(pageScope.value))

// --- Background effect (per-page) ---
const DEFAULT_BG_EFFECT: BgEffect = {
  effect: 'none',
  stars: 600,
  drift: 'left',
  speed: 'normal',
  shooting: true,
  parallax: true,
}

/** Per-page bg effect overrides. 'site' is the site-wide default. */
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
  || cardStyle.value !== cardStyleOriginal.value
)

/** Which pages have overrides (effect !== 'none') */
/** The bg effect to pass to FixturePreview — page-specific or site-wide fallback, with target injected */
const activeBgEffectForPreview = computed(() => {
  // Preview always uses 'body' as target (fixture doesn't have page-specific containers)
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

// --- Background image props for live preview ---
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

// --- Decoration layers (stored in DB as JSON, not CSS vars) ---
const decoLayers = ref<DecorationLayer[]>([])
const decoLayersOriginal = ref('[]')

const isDecoDirty = computed(() =>
  JSON.stringify(decoLayers.value) !== decoLayersOriginal.value
)

// --- Background panel helpers ---
const currentBgColor = computed(() => {
  const v = cssVars.value.find(v => v.name === 'bg')
  return v?.value ?? '#fafafa'
})

const currentBgImage = computed(() => {
  const v = cssVars.value.find(v => v.name === 'bg-image')
  return v?.value ?? 'none'
})

const currentBgSize = computed(() => {
  const v = cssVars.value.find(v => v.name === 'bg-size')
  return v?.value ?? 'cover'
})

const currentBgPosition = computed(() => {
  const v = cssVars.value.find(v => v.name === 'bg-position')
  return v?.value ?? 'center center'
})

const currentBgRepeat = computed(() => {
  const v = cssVars.value.find(v => v.name === 'bg-repeat')
  return v?.value ?? 'no-repeat'
})

const currentBgAttachment = computed(() => {
  const v = cssVars.value.find(v => v.name === 'bg-attachment')
  return v?.value ?? 'scroll'
})

const currentBgOpacity = computed(() => {
  const v = cssVars.value.find(v => v.name === 'bg-opacity')
  return v?.value ?? '1'
})

const currentBgBlend = computed(() => {
  const v = cssVars.value.find(v => v.name === 'bg-blend')
  return v?.value ?? 'normal'
})

const currentBgFilm = computed(() => {
  const v = cssVars.value.find(v => v.name === 'bg-film')
  return v?.value ?? 'none'
})

const currentBgCrush = computed(() => {
  const v = cssVars.value.find(v => v.name === 'bg-crush')
  return parseInt(v?.value ?? '0', 10)
})

const currentContentBg = computed(() => {
  const v = cssVars.value.find(v => v.name === 'content-bg')
  return v?.value ?? 'var(--bg)'
})

const currentContentRadius = computed(() => {
  const v = cssVars.value.find(v => v.name === 'content-radius')
  return v?.value ?? '0'
})

// --- Seed palette ---
const seedColor = ref('#2563eb')
const showSeedPicker = ref(false)

// --- Groups ---
const activeGroup = ref('colors')
const editorRef = ref<InstanceType<typeof UiEditor> | null>(null)

const activeGroupVars = computed(() => {
  const group = VAR_GROUPS.find(g => g.key === activeGroup.value)
  if (!group) return []
  const filter = editorRef.value?.filterText?.toLowerCase() ?? ''
  return group.vars
    .map(name => cssVars.value.find(v => v.name === name))
    .filter((v): v is BaseCssVar => !!v)
    // Filter out font vars — typography group handles them with its own UI
    .filter(v => v.kind !== 'font')
    // Apply panel filter
    .filter(v => !filter || v.name.includes(filter) || varLabel(v.name).toLowerCase().includes(filter))
})

// --- Computed ---
const isDirty = computed(() => fileContent.value !== originalContent.value || isBgDirty.value || isDecoDirty.value)
const hasDecoImage = computed(() => {
  const v = cssVarsLight.value.find(v => v.name === 'deco-image')
  return v ? v.value !== 'none' : false
})

// --- Load ---
const { loading } = usePageLoad(async () => {
  const styleFile = await getThemeFile(themeSlug, 'static/style.css')

  // Ensure all required CSS vars exist (older themes may lack bg-size etc.)
  const migrated = ensureRequiredVars(styleFile.content)
  fileContent.value = migrated
  originalContent.value = migrated
  reparseVars()
  snapshotOriginalVars()

  // Default seed to current accent
  const accent = cssVarsLight.value.find(v => v.name === 'accent')
  if (accent && /^#[0-9a-f]{3,8}$/i.test(accent.value)) {
    seedColor.value = accent.value
  }

  await loadFonts()
  ensureFontsLoaded()

  // Load background effect config from DB
  try {
    const settings = await getSettings()
    // New per-page format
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
  } catch {
    // Non-critical
  }
}, error)

function reparseVars() {
  cssVarsLight.value = parseCssVars(fileContent.value, 'light')
  cssVarsDark.value = parseCssVars(fileContent.value, 'dark')
}

function snapshotOriginalVars() {
  originalVarsLight.value = Object.fromEntries(
    cssVarsLight.value.map(v => [v.name, v.value])
  )
  originalVarsDark.value = Object.fromEntries(
    cssVarsDark.value.map(v => [v.name, v.value])
  )
}

// --- Update CSS var in file content ---
function updateCssVar(name: string, newValue: string) {
  if (isReadOnly.value) return

  if (editMode.value === 'light') {
    // Target :root block
    fileContent.value = replaceVarInBlock(
      fileContent.value, /:root\s*\{[^}]+\}/, name, newValue,
    )
  } else {
    // Target both dark blocks (explicit + @media auto)
    fileContent.value = replaceVarInBlock(
      fileContent.value, /\[data-theme="dark"\]\s*\{[^}]+\}/, name, newValue,
    )
    fileContent.value = replaceVarInBlock(
      fileContent.value, /:root:not\(\[data-theme="light"\]\)\s*\{[^}]+\}/, name, newValue,
    )
  }

  // Update reactive var list
  const v = cssVars.value.find(v => v.name === name)
  if (v) {
    v.value = newValue
    if (!(name in RANGE_META) && !(name in KIND_OVERRIDES)) {
      v.kind = classifyValue(newValue)
    }
  }

  injectCssVar(name, newValue)
}

/** Update bg-image in :root (shared across light/dark) so the wallpaper
 *  shows in both modes. The dark block inherits from :root unless
 *  explicitly overridden. */
function updateBgImage(value: string) {
  if (isReadOnly.value) return
  // Always write to :root so both modes get the image
  fileContent.value = replaceVarInBlock(
    fileContent.value, /:root\s*\{[^}]+\}/, 'bg-image', value,
  )
  // Update reactive state for whichever mode is active
  const v = cssVars.value.find(v => v.name === 'bg-image')
  if (v) v.value = value
  // Also update the other mode's reactive list so switching modes shows it
  const other = editMode.value === 'light' ? cssVarsDark.value : cssVarsLight.value
  const ov = other.find(v => v.name === 'bg-image')
  if (ov) ov.value = value
  injectCssVar('bg-image', value)
}

/** Update a bg-* property in :root (shared across light/dark), like bg-size, bg-position, etc. */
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

  // Set the CSS var on :root (for completeness)
  injectCssVar(name, value)
  // Preview updates via the reactive previewBgImage computed → FixturePreview bgImage prop
}

// --- Seed palette generation ---
function applySeed() {
  if (isReadOnly.value) return
  fileContent.value = applySeedToCSS(fileContent.value, seedColor.value)
  reparseVars()

  // Inject all vars for the current mode into the preview
  for (const v of cssVars.value) {
    injectCssVar(v.name, v.value)
  }
}

// --- Reset to saved state ---
function resetAll() {
  fileContent.value = originalContent.value
  reparseVars()
  syncPreviewMode()
  for (const v of cssVars.value) {
    injectCssVar(v.name, v.value)
  }
}

// --- Preview mode sync ---
function syncPreviewMode() {
  try {
    const doc = previewRef.value?.contentDocument
    if (!doc) return
    if (editMode.value === 'dark') {
      doc.documentElement.setAttribute('data-theme', 'dark')
    } else {
      doc.documentElement.removeAttribute('data-theme')
    }
    // Inject current mode's vars into preview
    for (const v of cssVars.value) {
      doc.documentElement.style.setProperty(`--${v.name}`, v.value)
    }

    // Note: .page-bg properties are handled via FixturePreview's bgImage prop,
    // which bakes them into the HTML with absolute URLs for blob iframe context.
  } catch {
    // Cross-origin or iframe not ready
  }
}

watch(editMode, () => {
  openPicker.value = null
  syncPreviewMode()
})

watch(activeGroup, (group) => {
  // Auto-switch preview to homepage when entering Background tab
  // Don't override the preview tab when switching panels — respect the user's selection
})

// --- Shared helpers ---
function injectCssVar(name: string, value: string) {
  try {
    const doc = previewRef.value?.contentDocument
    doc?.documentElement.style.setProperty(`--${name}`, value)
  } catch {
    // Cross-origin or iframe not ready
  }
}

// --- Save ---
function save() {
  if (isReadOnly.value) return
  doSave(async () => {
    building.value = true
    try {
      await updateThemeFile(themeSlug, 'static/style.css', fileContent.value)
      originalContent.value = fileContent.value
      snapshotOriginalVars()
      // Save per-page background effects if changed
      if (isBgDirty.value) {
        await updateSettings({
          page_bg_effects: JSON.stringify({ ...pageBgEffects.value, _cardStyle: cardStyle.value }),
        })
        pageBgEffectsOriginal.value = JSON.stringify(pageBgEffects.value)
        cardStyleOriginal.value = cardStyle.value
      }
      // Save decoration layers if changed
      if (isDecoDirty.value) {
        await updateSettings({
          decoration_layers: JSON.stringify(decoLayers.value),
        })
        decoLayersOriginal.value = JSON.stringify(decoLayers.value)
      }
      await triggerBuild()
      refreshPreview()
    } finally {
      building.value = false
    }
  })
}

function refreshPreview() {
  fixtureRef.value?.renderPreview()
  // syncPreviewMode is called via @loaded event after the double-buffer swap
}

</script>

<template>
  <!-- Loading -->
  <template v-if="loading">
    <div class="px-8 py-5 bg-white border-b border-gray-200 shrink-0">
      <h1 class="text-xl font-semibold text-gray-900">Loading...</h1>
    </div>
    <div class="flex-1 flex items-center justify-center">
      <span class="text-sm text-gray-400">Loading theme...</span>
    </div>
  </template>

  <template v-else>
    <!-- Read-only banner -->
    <div v-if="isReadOnly" class="px-6 py-2 bg-amber-50 text-amber-700 text-sm border-b border-amber-200 flex items-center gap-2 shrink-0">
      <div class="i-carbon-information text-base"></div>
      Default theme is read-only. Create a new theme to customize.
    </div>

    <!-- Error -->
    <div v-if="error" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 flex items-center gap-2 shrink-0">
      {{ error }}
      <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="error = ''">dismiss</button>
    </div>

    <UiEditor
      ref="editorRef"
      :groups="visibleGroups"
      v-model:activeGroup="activeGroup"
      :read-only="isReadOnly"
      :is-dirty="isDirty"
      :saving="saving"
      :save-status="saveStatus"
      :building="building"
      :hide-config="false"
      @save="save"
      @reset="resetAll"
      @refresh-preview="refreshPreview"
    >
      <template #toolbar-start>
        <!-- Navigation -->
        <button
          class="text-sm text-gray-500 hover:text-gray-900 bg-transparent border-none cursor-pointer flex items-center gap-1 px-2 py-1 rounded hover:bg-gray-100 transition-colors"
          @click="router.push('/themes')"
        >
          <div class="i-carbon-arrow-left text-base"></div>
          Themes
        </button>
        <span class="text-sm font-semibold text-gray-900">{{ themeSlug }}</span>
        <span v-if="isReadOnly" class="text-xs text-gray-400 flex items-center gap-1">
          <div class="i-carbon-locked text-sm"></div>
          Built-in
        </span>

        <div class="w-px h-5 bg-gray-200 mx-1.5"></div>

        <!-- Light / Dark -->
        <div class="flex items-center rounded-md ring-1 ring-gray-200 overflow-hidden">
          <button
            class="px-2.5 py-1 text-xs border-none cursor-pointer transition-colors"
            :class="editMode === 'light'
              ? 'bg-amber-50 text-amber-700 font-medium'
              : 'bg-white text-gray-400 hover:text-gray-600'"
            @click="editMode = 'light'"
          >
            <div class="i-carbon-sun inline-block text-sm align-middle mr-0.5"></div>
            Light
          </button>
          <button
            class="px-2.5 py-1 text-xs border-none cursor-pointer transition-colors"
            :class="editMode === 'dark'
              ? 'bg-gray-800 text-gray-100 font-medium'
              : 'bg-white text-gray-400 hover:text-gray-600'"
            @click="editMode = 'dark'"
          >
            <div class="i-carbon-moon inline-block text-sm align-middle mr-0.5"></div>
            Dark
          </button>
        </div>

        <!-- Page scope -->
        <SearchSelect
          v-model="pageScope"
          :options="PAGE_SCOPE_OPTIONS"
          label-key="label"
          value-key="value"
          icon-key="icon"
          :icon="PAGE_SCOPE_OPTIONS.find(o => o.value === pageScope)?.icon || 'i-carbon-earth'"
          placeholder="All pages"
          :clearable="false"
        />
      </template>

      <template #preview>
        <FixturePreview
          ref="fixtureRef"
          :theme="themeSlug"
          :bg-effect="activeBgEffectForPreview"
          :card-style="cardStyle"
          :allowed-tabs="scopeAllowedTabs"
          :deco-layers="decoLayers"
          :bg-image="previewBgImage"
          class="flex-1"
          @loaded="syncPreviewMode"
        />
      </template>

      <template #config>
        <!-- Typography panel -->
        <div v-if="activeGroup === 'typography'">
          <div class="flex items-center gap-1 mb-2">
            <button
              class="px-2 py-1 text-xs rounded-md border-none cursor-pointer transition-colors"
              :class="fontPanelTab === 'select'
                ? 'bg-indigo-50 text-indigo-700 font-medium'
                : 'bg-transparent text-gray-400 hover:text-gray-600 hover:bg-gray-50'"
              @click="fontPanelTab = 'select'"
            >Select</button>
            <button
              class="px-2 py-1 text-xs rounded-md border-none cursor-pointer transition-colors"
              :class="fontPanelTab === 'manage'
                ? 'bg-indigo-50 text-indigo-700 font-medium'
                : 'bg-transparent text-gray-400 hover:text-gray-600 hover:bg-gray-50'"
              @click="fontPanelTab = 'manage'"
            >
              Upload
              <span v-if="fontFamilies.length" class="text-[10px] text-gray-300 ml-0.5">{{ fontFamilies.length }}</span>
            </button>
          </div>

          <!-- Select tab -->
          <template v-if="fontPanelTab === 'select'">
            <label class="text-xs text-gray-500 block mb-1.5">Font family</label>
            <SearchSelect
              :model-value="currentFontValue"
              :options="fontOptions"
              :disabled="isReadOnly"
              placeholder="Select font..."
              @update:model-value="selectFont($event as string)"
            />
            <div class="mt-4">
              <label class="text-xs text-gray-400 block mb-1.5">Preview</label>
              <div
                class="px-3 py-3 rounded-md border border-gray-200 bg-gray-50 leading-relaxed"
                :style="{ fontFamily: previewFontCss }"
              >
                <div class="text-base mb-1">The quick brown fox jumps over the lazy dog.</div>
                <div class="text-sm text-gray-500 mb-2">ABCDEFGHIJKLM abcdefghijklm 0123456789</div>
                <div class="text-xs text-gray-400">
                  <span class="font-bold">Bold</span> &middot;
                  <span class="italic">Italic</span> &middot;
                  <span class="font-bold italic">Bold Italic</span>
                </div>
              </div>
            </div>
          </template>

          <!-- Upload tab -->
          <FontManager
            v-if="fontPanelTab === 'manage'"
            :families="fontFamilies"
            :theme-slug="themeSlug"
            :read-only="isReadOnly"
            @refresh="loadFonts(); refreshPreview()"
          />
        </div>

        <!-- Override / inherit indicator (background panel only) -->
        <div v-if="activeGroup === 'background' && pageScope !== 'site'">
          <div v-if="bgEffect.effect !== 'none'" class="flex items-center justify-between px-2.5 py-1.5 mb-3 rounded-md bg-indigo-50 ring-1 ring-indigo-200 text-xs text-indigo-700">
            <span class="flex items-center gap-1.5">
              <div class="w-1.5 h-1.5 rounded-full bg-indigo-500" />
              {{ PAGE_SCOPE_OPTIONS.find(o => o.value === pageScope)?.label }} override
            </span>
            <button
              class="text-indigo-400 hover:text-indigo-700 bg-transparent border-none cursor-pointer text-xs underline underline-offset-2"
              @click="bgEffect = { ...DEFAULT_BG_EFFECT }"
            >Clear</button>
          </div>
          <div v-else class="flex items-center gap-1.5 px-2.5 py-1.5 mb-3 rounded-md bg-emerald-50 ring-1 ring-emerald-200 text-xs text-emerald-700">
            <div class="i-carbon-arrow-left text-xs" />
            Inheriting from site-wide
          </div>
        </div>

        <!-- Background panel (consolidated: solid + gradient + image + effect) -->
        <BackgroundPanel
          v-if="activeGroup === 'background'"
          :bg-color="currentBgColor"
          :bg-image="currentBgImage"
          :bg-effect="bgEffect"
          :bg-size="currentBgSize"
          :bg-position="currentBgPosition"
          :bg-repeat="currentBgRepeat"
          :bg-attachment="currentBgAttachment"
          :bg-opacity="currentBgOpacity"
          :bg-blend="currentBgBlend"
          :bg-film="currentBgFilm"
          :bg-crush="currentBgCrush"
          :read-only="isReadOnly"
          :original-bg-color="originalVars['bg']"
          :original-bg-image="originalVars['bg-image']"
          @update:bg-color="updateCssVar('bg', $event)"
          @update:bg-image="updateBgImage($event)"
          @update:bg-effect="bgEffect = $event"
          @update:bg-prop="updateBgProp"
        />

        <!-- Body panel (content area background) -->
        <BodyPanel
          v-if="activeGroup === 'body'"
          :content-bg="currentContentBg"
          :content-radius="currentContentRadius"
          :resolved-bg="currentBgColor"
          :read-only="isReadOnly"
          :original-content-bg="originalVars['content-bg']"
          :auth-mode="isAuthScope"
          :card-style="cardStyle"
          :bg-effect="bgEffect.effect"
          @update:content-bg="updateCssVar('content-bg', $event)"
          @update:content-radius="updateCssVar('content-radius', $event)"
          @update:card-style="cardStyle = $event"
          @update:bg-effect="bgEffect = $event"
        />

        <!-- Seed section (Colors group only) -->
        <template v-if="activeGroup === 'colors' && !isReadOnly">
          <h3 class="text-[10px] font-semibold text-gray-400 uppercase tracking-wider mb-2">Seed</h3>
          <p class="text-[10px] text-gray-400 mb-2">Pick a base color to auto-generate a matching palette.</p>
          <div class="flex items-center gap-2 mb-3">
            <button
              class="w-7 h-7 rounded-md border border-gray-300 cursor-pointer shrink-0 p-0"
              :style="{ background: seedColor }"
              @click="showSeedPicker = !showSeedPicker"
            ></button>
            <input
              type="text"
              v-model="seedColor"
              class="w-20 px-1.5 py-1 text-xs font-mono rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400"
            >
            <button
              class="px-2 py-1 text-xs rounded-md bg-indigo-500 text-white hover:bg-indigo-600 border-none cursor-pointer transition-colors whitespace-nowrap"
              @click="applySeed"
            >
              Generate
            </button>
          </div>
          <div v-if="showSeedPicker" class="mb-3">
            <ChromePicker
              :model-value="seedColor"
              @update:model-value="(c: any) => seedColor = colorToHex(typeof c === 'string' ? c : c.hex)"
            />
          </div>
        </template>

        <!-- Manual colors section header -->
        <h3
          v-if="activeGroup === 'colors'"
          class="text-[10px] font-semibold text-gray-400 uppercase tracking-wider mb-2"
        >Manual</h3>

        <!-- Decoration panel (layer-based, replaces VarFieldList for decoration group) -->
        <DecorationPanel
          v-if="activeGroup === 'decoration'"
          :layers="decoLayers"
          :read-only="isReadOnly"
          @update:layers="decoLayers = $event"
        />

        <!-- Variable fields (groups with custom UI are excluded) -->
        <div v-if="activeGroupVars.length > 0 && !['background', 'body', 'decoration'].includes(activeGroup)">
          <VarFieldList
            :vars="activeGroupVars"
            :read-only="isReadOnly"
            :has-deco-image="hasDecoImage"
            :originals="originalVars"
            @update="updateCssVar"
            @pick-color="openPickerAt"
            @pick-image="mediaPickerVar = $event"
          />
        </div>
        <div v-else-if="!['background', 'body', 'decoration'].includes(activeGroup) && activeGroupVars.length === 0" class="text-sm text-gray-400">
          No {{ editMode }} mode overrides for this group.
        </div>
      </template>
    </UiEditor>

    <!-- Color picker popover (teleported to body to avoid overflow clipping) -->
    <Teleport to="body">
      <div
        v-if="pickerVar && !isReadOnly"
        data-color-picker
        class="fixed z-[9999]"
        :style="{ top: pickerPosition.top + 'px', left: pickerPosition.left + 'px' }"
        @mousedown.stop
      >
        <ChromePicker
          :model-value="pickerColor"
          @update:model-value="handlePickerChange(pickerVar.name, $event, updateCssVar)"
        />
      </div>
    </Teleport>

    <!-- Media picker modal -->
    <MediaPickerModal
      v-if="mediaPickerVar"
      @select="(url: string) => { updateCssVar(mediaPickerVar!, `url(${url})`); mediaPickerVar = null }"
      @close="mediaPickerVar = null"
    />
  </template>
</template>

<style scoped>
.slide-panel-enter-active,
.slide-panel-leave-active {
  transition: transform 0.2s ease;
}
.slide-panel-enter-from,
.slide-panel-leave-to {
  transform: translateX(-100%);
}
</style>
