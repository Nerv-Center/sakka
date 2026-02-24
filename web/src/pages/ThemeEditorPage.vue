<script setup lang="ts">
import { ref, computed, onMounted, onBeforeUnmount } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import {
  getThemeFile, updateThemeFile, triggerBuild,
  listAllPosts,
} from '../api/client'

const route = useRoute()
const router = useRouter()
const themeSlug = route.params.slug as string

// --- State ---
const fileContent = ref('')
const originalContent = ref('')
const loading = ref(true)
const saving = ref(false)
const error = ref('')
const saveStatus = ref<'idle' | 'saved' | 'unsaved'>('idle')
const building = ref(false)

// --- CSS variable state ---
interface CssVar {
  name: string
  value: string
  kind: 'color' | 'size' | 'text'
}
const cssVars = ref<CssVar[]>([])

// --- Color picker ---
const openPicker = ref<string | null>(null)

// --- Preview ---
const previewRef = ref<HTMLIFrameElement | null>(null)
const previewUrl = ref('/')

// --- Computed ---
const isDirty = computed(() => fileContent.value !== originalContent.value)

// --- Load ---
onMounted(async () => {
  try {
    const [styleFile, posts] = await Promise.all([
      getThemeFile(themeSlug, 'static/style.css'),
      listAllPosts().catch(() => []),
    ])

    fileContent.value = styleFile.content
    originalContent.value = styleFile.content
    cssVars.value = parseCssVars(styleFile.content)

    // Use a real post page for a richer preview
    if (posts.length > 0) {
      const p = posts[0]
      previewUrl.value = `/${p.space}/${p.category}/${p.slug}/`
    }
  } catch (e: any) {
    error.value = e.message || 'Failed to load theme'
  } finally {
    loading.value = false
  }

  window.addEventListener('keydown', handleKeydown)
})

onBeforeUnmount(() => {
  window.removeEventListener('keydown', handleKeydown)
  closePicker?.()
})

// --- CSS variable parsing ---
function parseCssVars(source: string): CssVar[] {
  const vars: CssVar[] = []
  const rootMatch = source.match(/:root\s*\{([^}]+)\}/)
  if (!rootMatch) return vars

  const body = rootMatch[1]
  const varRegex = /--([\w-]+)\s*:\s*([^;]+);/g
  let match
  while ((match = varRegex.exec(body)) !== null) {
    const name = match[1]
    const value = match[2].trim()
    vars.push({ name, value, kind: classifyValue(value) })
  }
  return vars
}

function classifyValue(value: string): 'color' | 'size' | 'text' {
  if (/^#[0-9a-f]{3,8}$/i.test(value)) return 'color'
  if (/^rgba?\(/i.test(value)) return 'color'
  if (/^hsla?\(/i.test(value)) return 'color'
  if (/^[\d.]+(?:rem|px|em|%)$/.test(value)) return 'size'
  return 'text'
}

function updateCssVar(name: string, newValue: string) {
  const regex = new RegExp(`(--${name}\\s*:\\s*)[^;]+(;)`)
  fileContent.value = fileContent.value.replace(regex, `$1${newValue}$2`)

  const v = cssVars.value.find(v => v.name === name)
  if (v) {
    v.value = newValue
    v.kind = classifyValue(newValue)
  }

  // Live-inject into preview iframe
  injectCssVar(name, newValue)

  saveStatus.value = 'unsaved'
}

function injectCssVar(name: string, value: string) {
  try {
    const doc = previewRef.value?.contentDocument
    doc?.documentElement.style.setProperty(`--${name}`, value)
  } catch {
    // Cross-origin or iframe not ready
  }
}

function colorToHex(value: string): string {
  if (/^#[0-9a-f]{6}$/i.test(value)) return value
  if (/^#[0-9a-f]{3}$/i.test(value)) {
    const r = value[1], g = value[2], b = value[3]
    return `#${r}${r}${g}${g}${b}${b}`
  }
  return value
}

function handlePickerChange(name: string, color: any) {
  // vue-color preserves the input format: since we pass a hex string,
  // it emits a hex string back (not an object with .hex/.hex8 props)
  const hex = typeof color === 'string' ? color
    : color.hex8 ? color.hex8.slice(0, 7)
    : color.hex
  if (hex && classifyValue(hex) === 'color') {
    updateCssVar(name, hex)
  }
}

let closePicker: (() => void) | null = null

function togglePicker(name: string) {
  if (openPicker.value === name) {
    openPicker.value = null
    closePicker?.()
    closePicker = null
    return
  }
  openPicker.value = name

  // Defer so the current click doesn't trigger the close handler
  requestAnimationFrame(() => {
    const handler = (e: MouseEvent) => {
      const picker = document.querySelector('[data-color-picker]')
      if (picker && picker.contains(e.target as Node)) return
      openPicker.value = null
      document.removeEventListener('mousedown', handler)
      closePicker = null
    }
    document.addEventListener('mousedown', handler)
    closePicker = () => document.removeEventListener('mousedown', handler)
  })
}

// --- Save ---
async function save() {
  if (saving.value) return
  saving.value = true
  error.value = ''
  building.value = true

  try {
    await updateThemeFile(themeSlug, 'static/style.css', fileContent.value)
    originalContent.value = fileContent.value
    saveStatus.value = 'saved'

    await triggerBuild()
    refreshPreview()
  } catch (e: any) {
    error.value = e.message || 'Save failed'
  } finally {
    saving.value = false
    building.value = false
  }
}

function refreshPreview() {
  if (previewRef.value) {
    previewRef.value.src = previewRef.value.src
  }
}

// --- Keyboard ---
function handleKeydown(e: KeyboardEvent) {
  const mod = e.ctrlKey || e.metaKey
  if (mod && !e.shiftKey && e.key === 's') {
    e.preventDefault()
    save()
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
    <!-- Toolbar -->
    <div class="px-4 py-2 bg-white border-b border-gray-200 flex items-center gap-3 shrink-0">
      <button
        class="text-sm text-gray-500 hover:text-gray-900 bg-transparent border-none cursor-pointer flex items-center gap-1 px-2 py-1 rounded hover:bg-gray-100 transition-colors"
        @click="router.push('/themes')"
      >
        <div class="i-carbon-arrow-left text-base"></div>
        Themes
      </button>

      <span class="text-sm font-semibold text-gray-900">{{ themeSlug }}</span>

      <div class="flex-1"></div>

      <!-- Save status -->
      <span class="text-xs text-gray-400" v-if="saveStatus === 'saved'">
        <span class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400 mr-1"></span>Saved
      </span>
      <span class="text-xs text-amber-500" v-else-if="saveStatus === 'unsaved' || isDirty">
        Unsaved changes
      </span>

      <!-- Building indicator -->
      <span v-if="building" class="text-xs text-indigo-500 flex items-center gap-1">
        <div class="i-carbon-renew text-sm animate-spin"></div>
        Building...
      </span>

      <!-- Refresh preview -->
      <button
        class="text-xs px-2.5 py-1 rounded-md border border-gray-300 text-gray-500 bg-white hover:bg-gray-50 cursor-pointer transition-colors flex items-center gap-1"
        @click="refreshPreview"
      >
        <div class="i-carbon-renew text-sm"></div>
        Refresh
      </button>

      <!-- Save -->
      <button
        class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50 disabled:cursor-not-allowed flex items-center gap-1.5"
        :disabled="!isDirty || saving"
        @click="save"
      >
        <div v-if="saving" class="i-carbon-renew text-base animate-spin"></div>
        {{ saving ? 'Saving...' : 'Save' }}
      </button>
    </div>

    <!-- Error -->
    <div v-if="error" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 flex items-center gap-2 shrink-0">
      {{ error }}
      <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="error = ''">dismiss</button>
    </div>

    <!-- Main layout: CSS controls + Preview -->
    <div class="flex-1 flex overflow-hidden">
      <!-- CSS variable controls -->
      <div class="w-80 border-r border-gray-200 bg-white overflow-y-auto p-5 shrink-0">
        <h3 class="text-xs font-semibold text-gray-400 uppercase tracking-wider mb-4">Style</h3>

        <div v-if="cssVars.length === 0" class="text-sm text-gray-400">
          No CSS custom properties found in :root.
        </div>

        <div v-else class="space-y-3">
          <div
            v-for="v in cssVars"
            :key="v.name"
            class="flex items-center gap-2.5"
          >
            <label class="text-xs text-gray-500 font-mono w-24 shrink-0 truncate" :title="'--' + v.name">
              {{ v.name }}
            </label>

            <!-- Color input -->
            <template v-if="v.kind === 'color'">
              <div class="relative flex-1 min-w-0 flex items-center gap-2">
                <button
                  class="w-7 h-7 rounded border border-gray-300 cursor-pointer p-0 shrink-0"
                  :style="{ backgroundColor: v.value }"
                  @click="togglePicker(v.name)"
                ></button>
                <input
                  type="text"
                  :value="v.value"
                  @change="updateCssVar(v.name, ($event.target as HTMLInputElement).value)"
                  class="flex-1 min-w-0 px-2 py-1 text-xs rounded border border-gray-300 font-mono bg-white outline-none focus:border-indigo-400"
                >
                <!-- Chrome picker popover -->
                <div
                  v-if="openPicker === v.name"
                  data-color-picker
                  class="absolute left-0 top-full mt-1 z-50"
                  @mousedown.stop
                >
                  <ChromePicker
                    :model-value="colorToHex(v.value)"
                    @update:model-value="handlePickerChange(v.name, $event)"
                  />
                </div>
              </div>
            </template>

            <!-- Size / text input -->
            <template v-else>
              <input
                type="text"
                :value="v.value"
                @change="updateCssVar(v.name, ($event.target as HTMLInputElement).value)"
                class="flex-1 min-w-0 px-2 py-1 text-xs rounded border border-gray-300 font-mono bg-white outline-none focus:border-indigo-400"
              >
            </template>
          </div>
        </div>
      </div>

      <!-- Preview pane -->
      <div class="flex-1 flex flex-col">
        <div class="px-3 py-1.5 border-b border-gray-100 text-xs text-gray-400 flex items-center gap-2 shrink-0">
          Preview
          <span v-if="building" class="text-amber-500">Rebuilding...</span>
        </div>
        <iframe
          ref="previewRef"
          :src="previewUrl"
          class="flex-1 w-full border-none bg-white"
        ></iframe>
      </div>
    </div>
  </template>
</template>
