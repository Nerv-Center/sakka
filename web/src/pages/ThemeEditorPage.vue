<script setup lang="ts">
import { ref, computed, watch, onMounted } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import {
  getThemeFile, updateThemeFile, triggerBuild, listThemeFonts,
} from '../api/client'
import type { FontFamily } from '../api/types'
import { parseCssVars, classifyValue, colorToHex, replaceVarInBlock, RANGE_META, VAR_GROUPS } from '../utils/css-vars'
import type { BaseCssVar } from '../utils/css-vars'
import { applySeedToCSS } from '../utils/seed-palette'
import { useSaveState } from '../composables/useSaveState'
import { useColorPicker } from '../composables/useColorPicker'
import MediaPickerModal from '../components/MediaPickerModal.vue'
import VarFieldList from '../components/theme/VarFieldList.vue'
import FontManager from '../components/theme/FontManager.vue'
import UiEditor from '../components/ui/UiEditor.vue'

const route = useRoute()
const router = useRouter()
const themeSlug = route.params.slug as string

// --- Read-only mode for the built-in default theme ---
const isReadOnly = computed(() => themeSlug === 'default')

// --- Shared state ---
const loading = ref(true)
const building = ref(false)
const { saving, saveStatus, error, save: doSave } = useSaveState()
const previewRef = ref<HTMLIFrameElement | null>(null)
const previewUrl = ref('/')

// --- Color picker (shared composable) ---
const { openPicker, togglePicker, handlePickerChange } = useColorPicker()
const pickerPosition = ref({ top: 0, left: 0 })

// --- Media picker ---
const mediaPickerVar = ref<string | null>(null)

// --- Font families ---
const fontFamilies = ref<FontFamily[]>([])

async function loadFonts() {
  try {
    fontFamilies.value = await listThemeFonts(themeSlug)
  } catch {
    // Non-critical — font picker will just show no uploaded fonts
  }
}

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

// --- Theme state ---
const fileContent = ref('')
const originalContent = ref('')

// --- Light / Dark mode editing ---
const editMode = ref<'light' | 'dark'>('light')
const cssVarsLight = ref<BaseCssVar[]>([])
const cssVarsDark = ref<BaseCssVar[]>([])

const cssVars = computed(() =>
  editMode.value === 'light' ? cssVarsLight.value : cssVarsDark.value,
)

// --- Seed palette ---
const seedColor = ref('#2563eb')

// --- Groups ---
const activeGroup = ref('colors')

const activeGroupVars = computed(() => {
  const group = VAR_GROUPS.find(g => g.key === activeGroup.value)
  if (!group) return []
  return group.vars
    .map(name => cssVars.value.find(v => v.name === name))
    .filter((v): v is BaseCssVar => !!v)
})

// --- Computed ---
const isDirty = computed(() => fileContent.value !== originalContent.value)
const hasDecoImage = computed(() => {
  const v = cssVarsLight.value.find(v => v.name === 'deco-image')
  return v ? v.value !== 'none' : false
})

// --- Load ---
onMounted(async () => {
  try {
    const styleFile = await getThemeFile(themeSlug, 'static/style.css')

    fileContent.value = styleFile.content
    originalContent.value = styleFile.content
    reparseVars()

    // Default seed to current accent
    const accent = cssVarsLight.value.find(v => v.name === 'accent')
    if (accent && /^#[0-9a-f]{3,8}$/i.test(accent.value)) {
      seedColor.value = accent.value
    }

    previewUrl.value = '/'
    await loadFonts()
  } catch (e: any) {
    error.value = e.message || 'Failed to load theme'
  } finally {
    loading.value = false
  }
})

function reparseVars() {
  cssVarsLight.value = parseCssVars(fileContent.value, 'light')
  cssVarsDark.value = parseCssVars(fileContent.value, 'dark')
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
    if (!(name in RANGE_META)) {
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
      await triggerBuild()
      refreshPreview()
    } finally {
      building.value = false
    }
  })
}

function refreshPreview() {
  const iframe = previewRef.value
  if (!iframe) return
  iframe.src = iframe.src
  iframe.addEventListener('load', () => {
    syncPreviewMode()
  }, { once: true })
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
        <iframe
          ref="previewRef"
          :src="previewUrl"
          sandbox="allow-same-origin allow-scripts"
          class="flex-1 w-full border-none bg-white"
        ></iframe>
      </template>

      <template #config>
        <!-- Seed palette (shown in Colors group) -->
        <div
          v-if="activeGroup === 'colors' && !isReadOnly"
          class="flex items-center gap-2 mb-3 pb-3 border-b border-gray-100"
        >
          <span class="text-xs text-gray-500 whitespace-nowrap">Seed</span>
          <input
            type="color"
            v-model="seedColor"
            class="w-7 h-7 p-0 border border-gray-300 rounded cursor-pointer"
          >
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

        <!-- Font manager (shown in Typography group) -->
        <FontManager
          v-if="activeGroup === 'typography'"
          :families="fontFamilies"
          :theme-slug="themeSlug"
          :read-only="isReadOnly"
          @refresh="loadFonts(); refreshPreview()"
        />

        <!-- Variable fields -->
        <div v-if="activeGroupVars.length > 0">
          <VarFieldList
            :vars="activeGroupVars"
            :read-only="isReadOnly"
            :has-deco-image="hasDecoImage"
            :font-families="fontFamilies"
            :theme-slug="themeSlug"
            @update="updateCssVar"
            @pick-color="openPickerAt"
            @pick-image="mediaPickerVar = $event"
          />
        </div>
        <div v-else class="text-sm text-gray-400">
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
          :model-value="colorToHex(pickerVar.value)"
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
