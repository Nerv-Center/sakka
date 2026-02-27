<script setup lang="ts">
import { ref, computed, onMounted, onBeforeUnmount } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import {
  getThemeFile, updateThemeFile, triggerBuild, listAllPosts,
} from '../api/client'
import { parseCssVars, classifyValue, colorToHex, varLabel, RANGE_META, parseRangeValue, formatRangeValue, VAR_GROUPS } from '../utils/css-vars'
import type { BaseCssVar } from '../utils/css-vars'
import { useColorPicker } from '../composables/useColorPicker'
import MediaPickerModal from '../components/MediaPickerModal.vue'

const route = useRoute()
const router = useRouter()
const themeSlug = route.params.slug as string

// --- Read-only mode for the built-in default theme ---
const isReadOnly = computed(() => themeSlug === 'default')

// --- Shared state ---
const loading = ref(true)
const saving = ref(false)
const building = ref(false)
const error = ref('')
const saveStatus = ref<'idle' | 'saved' | 'unsaved'>('idle')
const previewRef = ref<HTMLIFrameElement | null>(null)
const previewUrl = ref('/')

// --- Color picker (shared composable) ---
const { openPicker, togglePicker, handlePickerChange } = useColorPicker()
const pickerPosition = ref({ top: 0, left: 0 })

// --- Media picker ---
const mediaPickerVar = ref<string | null>(null)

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
const cssVars = ref<BaseCssVar[]>([])
const allPosts = ref<{ space: string; category: string; slug: string }[]>([])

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
  const v = cssVars.value.find(v => v.name === 'deco-image')
  return v ? v.value !== 'none' : false
})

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
    allPosts.value = posts

    // Pick preview URL
    if (allPosts.value.length > 0) {
      const p = allPosts.value[0]
      previewUrl.value = `/${p.space}/${p.category}/${p.slug}/`
    } else {
      previewUrl.value = '/'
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
})

// --- Update CSS var in file content ---
function updateCssVar(name: string, newValue: string) {
  if (isReadOnly.value) return
  const regex = new RegExp(`(--${name}\\s*:\\s*)[^;]+(;)`)
  fileContent.value = fileContent.value.replace(regex, `$1${newValue}$2`)

  const v = cssVars.value.find(v => v.name === name)
  if (v) {
    v.value = newValue
    if (!(name in RANGE_META)) {
      v.kind = classifyValue(newValue)
    }
  }

  injectCssVar(name, newValue)
  saveStatus.value = 'unsaved'
}

// --- Reset to saved state ---
function resetAll() {
  fileContent.value = originalContent.value
  cssVars.value = parseCssVars(originalContent.value)
  for (const v of cssVars.value) {
    injectCssVar(v.name, v.value)
  }
  saveStatus.value = 'idle'
}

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
async function save() {
  if (saving.value || isReadOnly.value) return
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
  const iframe = previewRef.value
  if (!iframe) return
  iframe.src = iframe.src
  iframe.addEventListener('load', () => {
    for (const v of cssVars.value) {
      injectCssVar(v.name, v.value)
    }
  }, { once: true })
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

      <span v-if="isReadOnly" class="text-xs text-gray-400 flex items-center gap-1">
        <div class="i-carbon-locked text-sm"></div>
        Built-in
      </span>

      <div class="flex-1"></div>

      <!-- Save status -->
      <span class="text-xs text-gray-400" v-if="saveStatus === 'saved' && !isDirty">
        <span class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400 mr-1"></span>Saved
      </span>
      <span class="text-xs text-amber-500" v-else-if="!isReadOnly && (saveStatus === 'unsaved' || isDirty)">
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

      <!-- Reset -->
      <button
        v-if="!isReadOnly && isDirty"
        class="text-xs px-2.5 py-1 rounded-md border border-gray-300 text-gray-500 bg-white hover:bg-gray-50 cursor-pointer transition-colors"
        @click="resetAll"
      >
        Reset
      </button>

      <!-- Save -->
      <button
        v-if="!isReadOnly"
        class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50 disabled:cursor-not-allowed flex items-center gap-1.5"
        :disabled="!isDirty || saving"
        @click="save"
      >
        <div v-if="saving" class="i-carbon-renew text-base animate-spin"></div>
        {{ saving ? 'Saving...' : 'Save' }}
      </button>
    </div>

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

    <!-- Main layout: Settings nav | Preview + Detail -->
    <div class="flex-1 flex overflow-hidden">
      <!-- Left: group nav -->
      <div class="w-14 border-r border-gray-200 bg-white shrink-0 flex flex-col items-center py-2 gap-1" data-group-tabs>
        <button
          v-for="group in VAR_GROUPS"
          :key="group.key"
          class="w-10 h-10 rounded-lg flex flex-col items-center justify-center gap-0.5 transition-colors border-none"
          :class="activeGroup === group.key
            ? 'bg-indigo-50 text-indigo-700'
            : 'bg-transparent text-gray-400 hover:bg-gray-50 hover:text-gray-600 cursor-pointer'"
          :title="group.label"
          @click="activeGroup = group.key"
        >
          <div :class="group.icon" class="text-base"></div>
          <span class="text-[9px] leading-none">{{ group.label }}</span>
        </button>
      </div>

      <!-- Right: Preview + Settings detail -->
      <div class="flex-1 flex flex-col overflow-hidden">
        <!-- Preview pane -->
        <div class="flex-1 flex flex-col min-h-0">
          <div class="px-3 py-1.5 border-b border-gray-100 text-xs text-gray-400 flex items-center gap-2 shrink-0">
            Preview
            <span v-if="building" class="text-amber-500">Rebuilding...</span>
          </div>
          <iframe
            ref="previewRef"
            :src="previewUrl"
            sandbox="allow-same-origin allow-scripts"
            class="flex-1 w-full border-none bg-white"
          ></iframe>
        </div>

        <!-- Settings detail panel -->
        <div class="h-48 shrink-0 border-t border-gray-200 bg-white overflow-y-auto" data-settings-detail>
          <div class="px-4 py-3">
            <div v-if="activeGroupVars.length === 0" class="text-sm text-gray-400">
              No variables in this group.
            </div>

            <div v-else class="flex flex-wrap gap-x-6 gap-y-3">
              <template
                v-for="v in activeGroupVars"
                :key="v.name"
              >
                <!-- Skip deco sliders when no image is set -->
                <template v-if="v.name.startsWith('deco-') && v.name !== 'deco-image' && !hasDecoImage">
                  <!-- hidden -->
                </template>
                <template v-else>
                  <div class="min-w-48">
                    <label class="text-xs text-gray-600 block mb-1" :title="varLabel(v.name)">
                      {{ varLabel(v.name) }}
                      <span class="text-[10px] text-gray-300 font-mono ml-1">--{{ v.name }}</span>
                    </label>

                    <!-- Color input -->
                    <template v-if="v.kind === 'color'">
                      <div class="flex items-center gap-2">
                        <button
                          class="w-8 h-8 rounded-md border border-gray-300 p-0 shrink-0"
                          :class="isReadOnly ? 'cursor-default' : 'cursor-pointer'"
                          :style="{ backgroundColor: v.value }"
                          @click="openPickerAt(v.name, $event)"
                        ></button>
                        <input
                          type="text"
                          :value="v.value"
                          :disabled="isReadOnly"
                          @change="updateCssVar(v.name, ($event.target as HTMLInputElement).value)"
                          class="w-24 px-2 py-1.5 text-xs rounded-md border border-gray-300 font-mono bg-white outline-none focus:border-indigo-400 disabled:bg-gray-50 disabled:text-gray-400"
                        >
                      </div>
                    </template>

                    <!-- Image input -->
                    <template v-else-if="v.kind === 'image'">
                      <div class="flex items-center gap-2">
                        <div
                          v-if="v.value.startsWith('url(')"
                          class="w-8 h-8 rounded-md border border-gray-300 bg-gray-50 overflow-hidden shrink-0"
                        >
                          <img
                            :src="v.value.replace(/^url\(/, '').replace(/\)$/, '')"
                            class="w-full h-full object-cover"
                          >
                        </div>
                        <div v-else class="w-8 h-8 rounded-md border border-gray-300 bg-gray-50 flex items-center justify-center shrink-0">
                          <div class="i-carbon-no-image text-sm text-gray-300"></div>
                        </div>
                        <button
                          v-if="!isReadOnly"
                          class="px-2.5 py-1.5 text-xs rounded-md border border-gray-300 text-gray-600 bg-white hover:bg-gray-50 cursor-pointer transition-colors"
                          @click="mediaPickerVar = v.name"
                        >
                          Browse
                        </button>
                        <button
                          v-if="!isReadOnly && v.value !== 'none'"
                          class="px-2.5 py-1.5 text-xs rounded-md border border-gray-300 text-gray-400 bg-white hover:bg-gray-50 cursor-pointer transition-colors"
                          @click="updateCssVar(v.name, 'none')"
                        >
                          Clear
                        </button>
                      </div>
                    </template>

                    <!-- Range slider input -->
                    <template v-else-if="v.kind === 'range'">
                      <div class="flex items-center gap-2">
                        <input
                          type="range"
                          :min="RANGE_META[v.name].min"
                          :max="RANGE_META[v.name].max"
                          :step="RANGE_META[v.name].step"
                          :value="parseRangeValue(v.value, RANGE_META[v.name])"
                          :disabled="isReadOnly"
                          @input="updateCssVar(v.name, formatRangeValue(+($event.target as HTMLInputElement).value, RANGE_META[v.name]))"
                          class="w-28 h-1.5 accent-indigo-500"
                        >
                        <input
                          type="text"
                          :value="v.value"
                          :disabled="isReadOnly"
                          @change="updateCssVar(v.name, ($event.target as HTMLInputElement).value)"
                          class="w-16 px-1.5 py-1.5 text-xs rounded-md border border-gray-300 font-mono bg-white outline-none focus:border-indigo-400 disabled:bg-gray-50 disabled:text-gray-400 text-right"
                        >
                      </div>
                    </template>

                    <!-- Size / text input -->
                    <template v-else>
                      <input
                        type="text"
                        :value="v.value"
                        :disabled="isReadOnly"
                        @change="updateCssVar(v.name, ($event.target as HTMLInputElement).value)"
                        class="w-48 px-2 py-1.5 text-xs rounded-md border border-gray-300 font-mono bg-white outline-none focus:border-indigo-400 disabled:bg-gray-50 disabled:text-gray-400"
                      >
                    </template>
                  </div>
                </template>
              </template>
            </div>
          </div>
        </div>
      </div>
    </div>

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
