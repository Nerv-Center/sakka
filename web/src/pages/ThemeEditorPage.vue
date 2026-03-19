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
import { parseCssVars, classifyValue, colorToHex, replaceVarInBlock, RANGE_META, VAR_GROUPS, KIND_OVERRIDES } from '@/utils/css-vars'
import type { BaseCssVar } from '@/utils/css-vars'
import { applySeedToCSS } from '@/utils/seed-palette'
import { useSaveState } from '@/composables/useSaveState'
import { usePageLoad } from '@/composables/usePageLoad'
import { useColorPicker } from '@/composables/useColorPicker'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import VarFieldList from '@/components/theme/VarFieldList.vue'
import FontManager from '@/components/theme/FontManager.vue'
import SearchSelect from '@/components/SearchSelect.vue'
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
const fontPanelOpen = ref(false)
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

// --- Background effect ---
interface BgEffect {
  effect: string
  target: string
  stars: number
  drift: string
  speed: string
  shooting: boolean
  parallax: boolean
}
const bgEffect = ref<BgEffect>({
  effect: 'none',
  target: '.home',
  stars: 600,
  drift: 'left',
  speed: 'normal',
  shooting: true,
  parallax: true,
})
const bgEffectOriginal = ref('')

const isBgDirty = computed(() =>
  JSON.stringify(bgEffect.value) !== bgEffectOriginal.value
)

// --- Background sub-tabs ---
const bgTab = ref<'generate' | 'wallpaper'>('generate')

// --- Gradient builder ---
const gradientDirection = ref('to bottom')
const gradientStops = ref([
  { color: '#020510', position: 0 },
  { color: '#0c2538', position: 100 },
])

const gradientPreview = computed(() => {
  const stops = gradientStops.value
    .map(s => `${s.color} ${s.position}%`)
    .join(', ')
  return `linear-gradient(${gradientDirection.value}, ${stops})`
})

function addGradientStop() {
  const last = gradientStops.value[gradientStops.value.length - 1]
  gradientStops.value.push({
    color: last?.color ?? '#000000',
    position: Math.min((last?.position ?? 50) + 20, 100),
  })
}

function removeGradientStop(index: number) {
  if (gradientStops.value.length > 2) {
    gradientStops.value.splice(index, 1)
  }
}

function applyGradient() {
  updateCssVar('bg-image', gradientPreview.value)
}

const CSS_BG_PRESETS = [
  { name: 'Night Sky', value: 'linear-gradient(to bottom, #010308 0%, #020510 20%, #06101e 65%, #0a1e30 92%, #0c2538 100%)' },
  { name: 'Sunset', value: 'linear-gradient(to bottom, #0f0c29, #302b63, #24243e)' },
  { name: 'Ocean', value: 'linear-gradient(135deg, #0c3547, #1a5276, #2980b9)' },
  { name: 'Forest', value: 'linear-gradient(to bottom, #0a1a0f, #1a3a2a, #2d5a3e)' },
  { name: 'Warm', value: 'linear-gradient(135deg, #2c1810, #4a2520, #6b3a30)' },
  { name: 'Dots', value: 'radial-gradient(circle, rgba(255,255,255,0.05) 1px, transparent 1px)' },
  { name: 'Grid', value: 'linear-gradient(rgba(255,255,255,0.03) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.03) 1px, transparent 1px)' },
]

// --- Seed palette ---
const seedColor = ref('#2563eb')
const showSeedPicker = ref(false)

// --- Groups ---
const activeGroup = ref('colors')

const activeGroupVars = computed(() => {
  const group = VAR_GROUPS.find(g => g.key === activeGroup.value)
  if (!group) return []
  return group.vars
    .map(name => cssVars.value.find(v => v.name === name))
    .filter((v): v is BaseCssVar => !!v)
    // Filter out font vars — typography group handles them with its own UI
    .filter(v => v.kind !== 'font')
})

// --- Computed ---
const isDirty = computed(() => fileContent.value !== originalContent.value || isBgDirty.value)
const hasDecoImage = computed(() => {
  const v = cssVarsLight.value.find(v => v.name === 'deco-image')
  return v ? v.value !== 'none' : false
})

// --- Load ---
const { loading } = usePageLoad(async () => {
  const styleFile = await getThemeFile(themeSlug, 'static/style.css')

  fileContent.value = styleFile.content
  originalContent.value = styleFile.content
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
    const raw = settings.runtime_settings['site.homepage_bg_effect']
    if (raw) {
      const parsed = JSON.parse(raw)
      bgEffect.value = { ...bgEffect.value, ...parsed }
    }
    bgEffectOriginal.value = JSON.stringify(bgEffect.value)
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
  } catch {
    // Cross-origin or iframe not ready
  }
}

watch(editMode, () => {
  openPicker.value = null
  syncPreviewMode()
})

watch(activeGroup, (group) => {
  fontPanelOpen.value = group === 'typography'
  // Auto-switch preview to homepage when entering Effects tab
  if (group === 'effects' && fixtureRef.value) {
    fixtureRef.value.activeTab = 'home'
  }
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
      // Save background effect if changed
      if (isBgDirty.value) {
        await updateSettings({
          homepage_bg_effect: JSON.stringify(bgEffect.value),
        })
        bgEffectOriginal.value = JSON.stringify(bgEffect.value)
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
  // Wait for iframe load then sync CSS vars
  const iframe = previewRef.value
  if (iframe) {
    iframe.addEventListener('load', () => syncPreviewMode(), { once: true })
  }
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
      :groups="VAR_GROUPS"
      v-model:activeGroup="activeGroup"
      :read-only="isReadOnly"
      :is-dirty="isDirty"
      :saving="saving"
      :save-status="saveStatus"
      :building="building"
      :hide-config="activeGroup === 'typography'"
      @save="save"
      @reset="resetAll"
      @refresh-preview="refreshPreview"
    >
      <template #toolbar-start>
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

        <!-- Light / Dark mode toggle -->
        <div class="flex items-center ml-2 rounded-md border border-gray-200 overflow-hidden">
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
            class="px-2.5 py-1 text-xs border-none border-l border-l-gray-200 cursor-pointer transition-colors"
            :class="editMode === 'dark'
              ? 'bg-gray-800 text-gray-100 font-medium'
              : 'bg-white text-gray-400 hover:text-gray-600'"
            @click="editMode = 'dark'"
          >
            <div class="i-carbon-moon inline-block text-sm align-middle mr-0.5"></div>
            Dark
          </button>
        </div>
      </template>

      <template #preview>
        <div class="flex-1 relative">
          <FixturePreview
            ref="fixtureRef"
            :theme="themeSlug"
            :bg-effect="bgEffect.effect !== 'none' ? bgEffect : null"
            class="absolute inset-0"
            @loaded="syncPreviewMode"
          />

          <!-- Font side panel (overlays preview) -->
          <Transition name="slide-panel">
            <div
              v-if="fontPanelOpen"
              class="absolute left-0 top-0 bottom-0 w-80 bg-white border-r border-gray-200 shadow-lg z-10 flex flex-col"
            >
              <!-- Panel header -->
              <div class="px-3 py-2 border-b border-gray-100 flex items-center justify-between shrink-0">
                <div class="flex items-center gap-1">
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
                <button
                  class="text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-100 transition-colors"
                  @click="fontPanelOpen = false; activeGroup = 'colors'"
                >
                  <div class="i-carbon-close text-sm"></div>
                </button>
              </div>

              <!-- Panel body -->
              <div class="flex-1 overflow-y-auto px-3 py-3">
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

                  <!-- Live preview -->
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
            </div>
          </Transition>
        </div>
      </template>

      <template #config>
        <!-- Background Effects panel -->
        <div v-if="activeGroup === 'effects'">
          <label class="text-xs text-gray-500 block mb-1.5">Background Effect</label>
          <select
            v-model="bgEffect.effect"
            :disabled="isReadOnly"
            class="w-full px-2 py-1.5 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400 mb-3"
          >
            <option value="none">None</option>
            <option value="starfield">Starfield</option>
          </select>

          <template v-if="bgEffect.effect !== 'none'">
            <label class="text-xs text-gray-500 block mb-1">Drift Direction</label>
            <div class="flex rounded-md border border-gray-200 overflow-hidden mb-3">
              <button
                v-for="dir in ['left', 'right', 'up', 'down', 'none']"
                :key="dir"
                :disabled="isReadOnly"
                class="flex-1 px-2 py-1.5 text-xs border-none cursor-pointer transition-colors capitalize"
                :class="bgEffect.drift === dir
                  ? 'bg-indigo-50 text-indigo-700 font-medium'
                  : 'bg-white text-gray-500 hover:bg-gray-50'"
                @click="bgEffect.drift = dir"
              >{{ dir }}</button>
            </div>

            <label class="text-xs text-gray-500 block mb-1">Speed</label>
            <div class="flex rounded-md border border-gray-200 overflow-hidden mb-3">
              <button
                v-for="sp in ['slow', 'normal', 'fast']"
                :key="sp"
                :disabled="isReadOnly"
                class="flex-1 px-2 py-1.5 text-xs border-none cursor-pointer transition-colors capitalize"
                :class="bgEffect.speed === sp
                  ? 'bg-indigo-50 text-indigo-700 font-medium'
                  : 'bg-white text-gray-500 hover:bg-gray-50'"
                @click="bgEffect.speed = sp"
              >{{ sp }}</button>
            </div>

            <label class="text-xs text-gray-500 block mb-1">
              Star Density
              <span class="text-gray-300 ml-1">{{ bgEffect.stars }}</span>
            </label>
            <input
              type="range"
              v-model.number="bgEffect.stars"
              :disabled="isReadOnly"
              min="100" max="1500" step="50"
              class="w-full mb-3"
            >

            <div class="flex flex-col gap-2 mb-3">
              <label class="flex items-center gap-2 text-xs text-gray-600 cursor-pointer">
                <input type="checkbox" v-model="bgEffect.shooting" :disabled="isReadOnly" class="accent-indigo-500">
                Shooting stars
              </label>
              <label class="flex items-center gap-2 text-xs text-gray-600 cursor-pointer">
                <input type="checkbox" v-model="bgEffect.parallax" :disabled="isReadOnly" class="accent-indigo-500">
                Mouse parallax
              </label>
            </div>

            <label class="text-xs text-gray-500 block mb-1">Target Element</label>
            <input
              type="text"
              v-model="bgEffect.target"
              :disabled="isReadOnly"
              class="w-full px-2 py-1.5 text-xs font-mono rounded border border-gray-300 bg-white outline-none focus:border-indigo-400"
              placeholder=".home"
            >
            <p class="text-[10px] text-gray-300 mt-1">CSS selector for the element to apply the effect to</p>
          </template>
        </div>

        <!-- Background panel with Generate / Wallpaper tabs -->
        <div v-if="activeGroup === 'background'">
          <div class="flex rounded-md border border-gray-200 overflow-hidden mb-3">
            <button
              class="flex-1 px-3 py-1.5 text-xs border-none cursor-pointer transition-colors"
              :class="bgTab === 'generate'
                ? 'bg-indigo-50 text-indigo-700 font-medium'
                : 'bg-white text-gray-500 hover:bg-gray-50'"
              @click="bgTab = 'generate'"
            >
              <div class="i-carbon-gradient inline-block text-sm align-middle mr-0.5"></div>
              Generate
            </button>
            <button
              class="flex-1 px-3 py-1.5 text-xs border-none cursor-pointer transition-colors"
              :class="bgTab === 'wallpaper'
                ? 'bg-indigo-50 text-indigo-700 font-medium'
                : 'bg-white text-gray-500 hover:bg-gray-50'"
              @click="bgTab = 'wallpaper'"
            >
              <div class="i-carbon-image inline-block text-sm align-middle mr-0.5"></div>
              Wallpaper
            </button>
          </div>

          <!-- Generate tab -->
          <template v-if="bgTab === 'generate'">
            <!-- Presets -->
            <label class="text-xs text-gray-500 block mb-1.5">Presets</label>
            <div class="grid grid-cols-4 gap-1.5 mb-3">
              <button
                v-for="preset in CSS_BG_PRESETS"
                :key="preset.name"
                :disabled="isReadOnly"
                class="h-8 rounded border border-gray-200 cursor-pointer transition-all hover:border-indigo-400 hover:scale-105 p-0"
                :style="{ background: preset.value }"
                :title="preset.name"
                @click="updateCssVar('bg-image', preset.value)"
              ></button>
            </div>

            <!-- Gradient builder -->
            <label class="text-xs text-gray-500 block mb-1.5">Custom Gradient</label>
            <div
              class="h-10 rounded-md border border-gray-200 mb-2"
              :style="{ background: gradientPreview }"
            ></div>

            <label class="text-xs text-gray-400 block mb-1">Direction</label>
            <select
              v-model="gradientDirection"
              :disabled="isReadOnly"
              class="w-full px-2 py-1 text-xs rounded border border-gray-300 bg-white outline-none focus:border-indigo-400 mb-2"
            >
              <option value="to bottom">Top → Bottom</option>
              <option value="to top">Bottom → Top</option>
              <option value="to right">Left → Right</option>
              <option value="135deg">Diagonal ↘</option>
              <option value="45deg">Diagonal ↗</option>
              <option value="to bottom right">Corner ↘</option>
            </select>

            <label class="text-xs text-gray-400 block mb-1">Color Stops</label>
            <div v-for="(stop, i) in gradientStops" :key="i" class="flex items-center gap-1.5 mb-1.5">
              <input
                type="color"
                v-model="stop.color"
                :disabled="isReadOnly"
                class="w-6 h-6 rounded border border-gray-300 cursor-pointer p-0"
              >
              <input
                type="text"
                v-model="stop.color"
                :disabled="isReadOnly"
                class="flex-1 px-1.5 py-0.5 text-xs font-mono rounded border border-gray-300 bg-white outline-none focus:border-indigo-400"
              >
              <input
                type="number"
                v-model.number="stop.position"
                :disabled="isReadOnly"
                min="0" max="100"
                class="w-12 px-1 py-0.5 text-xs rounded border border-gray-300 bg-white outline-none focus:border-indigo-400 text-center"
              >
              <span class="text-[10px] text-gray-300">%</span>
              <button
                v-if="gradientStops.length > 2"
                :disabled="isReadOnly"
                class="text-gray-300 hover:text-red-400 bg-transparent border-none cursor-pointer p-0.5"
                @click="removeGradientStop(i)"
              >
                <div class="i-carbon-close text-xs"></div>
              </button>
            </div>
            <div class="flex gap-2 mt-2">
              <button
                :disabled="isReadOnly"
                class="px-2 py-1 text-xs rounded bg-gray-100 text-gray-600 hover:bg-gray-200 border-none cursor-pointer transition-colors"
                @click="addGradientStop"
              >+ Stop</button>
              <button
                :disabled="isReadOnly"
                class="px-2.5 py-1 text-xs rounded bg-indigo-500 text-white hover:bg-indigo-600 border-none cursor-pointer transition-colors"
                @click="applyGradient"
              >Apply</button>
            </div>
          </template>

          <!-- Wallpaper tab -->
          <template v-if="bgTab === 'wallpaper'">
            <VarFieldList
              :vars="activeGroupVars"
              :read-only="isReadOnly"
              :has-deco-image="false"
              :originals="originalVars"
              @update="updateCssVar"
              @pick-color="openPickerAt"
              @pick-image="mediaPickerVar = $event"
            />
          </template>
        </div>

        <!-- Seed palette (shown in Colors group) -->
        <div
          v-if="activeGroup === 'colors' && !isReadOnly"
          class="mb-3 pb-3 border-b border-gray-100"
        >
          <div class="flex items-center gap-2">
            <span class="text-xs text-gray-500 whitespace-nowrap">Seed</span>
            <button
              class="w-7 h-7 rounded border border-gray-300 cursor-pointer shrink-0 p-0"
              :style="{ background: seedColor }"
              @click="showSeedPicker = !showSeedPicker"
            ></button>
            <input
              type="text"
              v-model="seedColor"
              class="w-20 px-1.5 py-1 text-xs font-mono rounded border border-gray-300 bg-white outline-none focus:border-indigo-400"
            >
            <button
              class="px-2.5 py-1 text-xs rounded-md bg-indigo-500 text-white hover:bg-indigo-600 border-none cursor-pointer transition-colors whitespace-nowrap"
              @click="applySeed"
            >
              Generate
            </button>
            <span class="text-[10px] text-gray-300">Pick a color, generate full palette</span>
          </div>
          <div v-if="showSeedPicker" class="mt-2">
            <ChromePicker
              :model-value="seedColor"
              @update:model-value="(c: any) => seedColor = colorToHex(typeof c === 'string' ? c : c.hex)"
            />
          </div>
        </div>

        <!-- Variable fields (groups with custom UI are excluded) -->
        <div v-if="activeGroupVars.length > 0 && activeGroup !== 'background' && activeGroup !== 'effects'">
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
        <div v-else-if="activeGroup !== 'background' && activeGroup !== 'effects' && activeGroupVars.length === 0" class="text-sm text-gray-400">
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
