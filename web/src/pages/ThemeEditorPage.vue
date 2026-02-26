<script setup lang="ts">
import { ref, computed, onMounted, onBeforeUnmount } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import {
  getThemeFile, updateThemeFile, triggerBuild,
  listAllPosts, listSpaces, getSpace, updateSpace, getSettings,
} from '../api/client'
import type { SpaceInfo } from '../api/types'
import { parseCssVars, classifyValue, colorToHex, varLabel } from '../utils/css-vars'
import type { BaseCssVar, OverrideCssVar } from '../utils/css-vars'
import { useColorPicker } from '../composables/useColorPicker'
import MediaPickerModal from '../components/MediaPickerModal.vue'

const route = useRoute()
const router = useRouter()
const themeSlug = route.params.slug as string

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
  const el = event.currentTarget as HTMLElement
  const rect = el.getBoundingClientRect()
  pickerPosition.value = { top: rect.bottom + 4, left: rect.left }
  togglePicker(name)
}

const pickerVar = computed(() => {
  if (!openPicker.value) return null
  return activeVars.value.find(v => v.name === openPicker.value) ?? null
})

// --- Scope: base theme or space override ---
type EditScope = { kind: 'base' } | { kind: 'space'; slug: string }
const editScope = ref<EditScope>({ kind: 'base' })
const isSpaceMode = computed(() => editScope.value.kind === 'space')

// --- Spaces using this theme ---
const spacesUsingTheme = ref<SpaceInfo[]>([])
const allPosts = ref<{ space: string; category: string; slug: string }[]>([])

// --- Base theme state ---
const baseFileContent = ref('')
const baseOriginalContent = ref('')
const baseCssVars = ref<BaseCssVar[]>([])

// --- Space override state ---
const spaceOverrideVars = ref<OverrideCssVar[]>([])
const spaceData = ref<SpaceInfo | null>(null)

// --- Computed ---
const isDirty = computed(() => {
  if (editScope.value.kind === 'base') {
    return baseFileContent.value !== baseOriginalContent.value
  }
  // Space mode
  if (!spaceData.value) return false
  const currentMap = buildStyleMap()
  const original = spaceData.value.style ?? {}
  const keys = new Set([...Object.keys(currentMap), ...Object.keys(original)])
  for (const k of keys) {
    if (currentMap[k] !== original[k]) return true
  }
  return false
})

const overrideCount = computed(() =>
  spaceOverrideVars.value.filter(v => v.override !== null).length
)

// --- Load ---
onMounted(async () => {
  try {
    const [styleFile, settings, spaces, posts] = await Promise.all([
      getThemeFile(themeSlug, 'static/style.css'),
      getSettings(),
      listSpaces(),
      listAllPosts().catch(() => []),
    ])

    // Base theme
    baseFileContent.value = styleFile.content
    baseOriginalContent.value = styleFile.content
    baseCssVars.value = parseCssVars(styleFile.content)
    allPosts.value = posts

    // Find spaces using this theme
    const defaultTheme = settings.config.default_theme ?? 'default'
    spacesUsingTheme.value = spaces.filter(s =>
      s.theme === themeSlug || (s.theme === null && themeSlug === defaultTheme)
    )

    // Pick preview URL for base mode
    pickPreviewUrl(null)

    // Check if we should start in space mode
    const spaceQuery = route.query.space as string | undefined
    if (spaceQuery) {
      await switchToSpace(spaceQuery)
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

// --- Preview URL ---
function pickPreviewUrl(spaceSlug: string | null) {
  if (spaceSlug) {
    const spacePosts = allPosts.value.filter(p => p.space === spaceSlug)
    if (spacePosts.length > 0) {
      const p = spacePosts[0]
      previewUrl.value = `/${p.space}/${p.category}/${p.slug}/`
    } else {
      previewUrl.value = `/${spaceSlug}/`
    }
  } else {
    if (allPosts.value.length > 0) {
      const p = allPosts.value[0]
      previewUrl.value = `/${p.space}/${p.category}/${p.slug}/`
    } else {
      previewUrl.value = '/'
    }
  }
}

// --- Scope switching ---
async function switchToSpace(slug: string) {
  try {
    const space = await getSpace(slug)
    spaceData.value = space
    const overrides = space.style ?? {}
    spaceOverrideVars.value = baseCssVars.value.map(v => ({
      name: v.name,
      defaultValue: v.value,
      override: overrides[v.name] ?? null,
      kind: classifyValue(overrides[v.name] ?? v.value),
    }))
    editScope.value = { kind: 'space', slug }
    pickPreviewUrl(slug)
    saveStatus.value = 'idle'
    router.replace({ query: { space: slug } })
  } catch (e: any) {
    error.value = e.message || 'Failed to load space'
  }
}

function switchToBase() {
  editScope.value = { kind: 'base' }
  spaceData.value = null
  spaceOverrideVars.value = []
  pickPreviewUrl(null)
  saveStatus.value = 'idle'
  router.replace({ query: {} })
}

function handleScopeChange(event: Event) {
  const value = (event.target as HTMLSelectElement).value
  if (value === '') {
    switchToBase()
  } else {
    switchToSpace(value)
  }
}

// --- Base mode: update CSS var in file content ---
function updateCssVar(name: string, newValue: string) {
  const regex = new RegExp(`(--${name}\\s*:\\s*)[^;]+(;)`)
  baseFileContent.value = baseFileContent.value.replace(regex, `$1${newValue}$2`)

  const v = baseCssVars.value.find(v => v.name === name)
  if (v) {
    v.value = newValue
    v.kind = classifyValue(newValue)
  }

  injectCssVar(name, newValue)
  saveStatus.value = 'unsaved'
}

// --- Space mode: set/clear overrides ---
function setOverride(name: string, value: string) {
  const v = spaceOverrideVars.value.find(v => v.name === name)
  if (v) {
    v.override = value
    v.kind = classifyValue(value)
    injectCssVar(name, value)
  }
  saveStatus.value = 'unsaved'
}

function clearOverride(name: string) {
  const v = spaceOverrideVars.value.find(v => v.name === name)
  if (v) {
    v.override = null
    v.kind = classifyValue(v.defaultValue)
    injectCssVar(name, v.defaultValue)
  }
  saveStatus.value = 'unsaved'
}

function clearAllOverrides() {
  for (const v of spaceOverrideVars.value) {
    if (v.override !== null) {
      v.override = null
      v.kind = classifyValue(v.defaultValue)
      injectCssVar(v.name, v.defaultValue)
    }
  }
  saveStatus.value = 'unsaved'
}

// --- Reset to saved state ---
function resetAll() {
  if (editScope.value.kind === 'base') {
    baseFileContent.value = baseOriginalContent.value
    baseCssVars.value = parseCssVars(baseOriginalContent.value)
    for (const v of baseCssVars.value) {
      injectCssVar(v.name, v.value)
    }
  } else {
    clearAllOverrides()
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

function applyVar(name: string, hex: string) {
  if (isSpaceMode.value) {
    setOverride(name, hex)
  } else {
    updateCssVar(name, hex)
  }
}

function getVarValue(v: BaseCssVar | OverrideCssVar): string {
  if ('override' in v) return v.override ?? v.defaultValue
  return v.value
}

function getVarPlaceholder(v: BaseCssVar | OverrideCssVar): string | undefined {
  if ('defaultValue' in v) return v.defaultValue
  return undefined
}

function isOverridden(v: BaseCssVar | OverrideCssVar): boolean {
  return 'override' in v && v.override !== null
}

// --- Build style map for space save ---
function buildStyleMap(): Record<string, string> {
  const map: Record<string, string> = {}
  for (const v of spaceOverrideVars.value) {
    if (v.override !== null) {
      map[v.name] = v.override
    }
  }
  return map
}

// --- Active vars (what the template iterates over) ---
const activeVars = computed(() =>
  isSpaceMode.value ? spaceOverrideVars.value : baseCssVars.value
)

// --- Save ---
async function save() {
  if (saving.value) return
  saving.value = true
  error.value = ''
  building.value = true

  try {
    if (editScope.value.kind === 'base') {
      await updateThemeFile(themeSlug, 'static/style.css', baseFileContent.value)
      baseOriginalContent.value = baseFileContent.value
    } else {
      const styleMap = buildStyleMap()
      const updated = await updateSpace(editScope.value.slug, { style: styleMap })
      spaceData.value = updated
    }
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

      <!-- Scope selector -->
      <select
        v-if="spacesUsingTheme.length > 0"
        :value="editScope.kind === 'base' ? '' : editScope.slug"
        @change="handleScopeChange"
        class="text-xs px-2 py-1 rounded border border-gray-200 bg-white outline-none cursor-pointer"
        data-scope-selector
      >
        <option value="">Base Theme</option>
        <option v-for="s in spacesUsingTheme" :key="s.slug" :value="s.slug">
          {{ s.name }}
        </option>
      </select>

      <div class="flex-1"></div>

      <!-- Save status -->
      <span class="text-xs text-gray-400" v-if="saveStatus === 'saved' && !isDirty">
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

      <!-- Reset -->
      <button
        v-if="isDirty"
        class="text-xs px-2.5 py-1 rounded-md border border-gray-300 text-gray-500 bg-white hover:bg-gray-50 cursor-pointer transition-colors"
        @click="resetAll"
      >
        Reset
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
        <!-- Section heading -->
        <div class="flex items-center gap-2 mb-4">
          <h3 class="text-xs font-semibold text-gray-400 uppercase tracking-wider">
            {{ isSpaceMode ? 'Style Overrides' : 'Style' }}
          </h3>
          <span v-if="isSpaceMode && overrideCount > 0" class="text-[10px] bg-indigo-100 text-indigo-600 px-1.5 py-0.5 rounded-full">
            {{ overrideCount }}
          </span>
        </div>

        <div v-if="activeVars.length === 0" class="text-sm text-gray-400">
          No CSS custom properties found in :root.
        </div>

        <div v-else class="space-y-3">
          <div
            v-for="v in activeVars"
            :key="v.name"
            class="flex items-center gap-2.5"
            :class="{ 'opacity-50': isSpaceMode && !isOverridden(v) }"
          >
            <div class="w-28 shrink-0">
              <label class="text-xs text-gray-600 block truncate" :title="varLabel(v.name)">
                {{ varLabel(v.name) }}
              </label>
              <span class="text-[10px] text-gray-300 font-mono">--{{ v.name }}</span>
            </div>

            <!-- Color input -->
            <template v-if="v.kind === 'color'">
              <div class="flex-1 min-w-0 flex items-center gap-2">
                <button
                  class="w-7 h-7 rounded border border-gray-300 cursor-pointer p-0 shrink-0"
                  :style="{ backgroundColor: getVarValue(v) }"
                  @click="openPickerAt(v.name, $event)"
                ></button>
                <input
                  type="text"
                  :value="getVarValue(v)"
                  :placeholder="getVarPlaceholder(v)"
                  @change="applyVar(v.name, ($event.target as HTMLInputElement).value)"
                  class="flex-1 min-w-0 px-2 py-1 text-xs rounded border border-gray-300 font-mono bg-white outline-none focus:border-indigo-400"
                >
              </div>
            </template>

            <!-- Image input -->
            <template v-else-if="v.kind === 'image'">
              <div class="flex-1 min-w-0 flex items-center gap-1.5">
                <div
                  v-if="getVarValue(v).startsWith('url(')"
                  class="w-7 h-7 rounded border border-gray-300 bg-gray-50 overflow-hidden shrink-0"
                >
                  <img
                    :src="getVarValue(v).replace(/^url\(/, '').replace(/\)$/, '')"
                    class="w-full h-full object-cover"
                  >
                </div>
                <div v-else class="w-7 h-7 rounded border border-gray-300 bg-gray-50 flex items-center justify-center shrink-0">
                  <div class="i-carbon-no-image text-xs text-gray-300"></div>
                </div>
                <button
                  class="px-2 py-1 text-[10px] rounded border border-gray-300 text-gray-600 bg-white hover:bg-gray-50 cursor-pointer transition-colors"
                  @click="mediaPickerVar = v.name"
                >
                  Browse
                </button>
                <button
                  v-if="getVarValue(v) !== 'none'"
                  class="px-2 py-1 text-[10px] rounded border border-gray-300 text-gray-400 bg-white hover:bg-gray-50 cursor-pointer transition-colors"
                  @click="applyVar(v.name, 'none')"
                >
                  Clear
                </button>
              </div>
            </template>

            <!-- Size / text input -->
            <template v-else>
              <input
                type="text"
                :value="getVarValue(v)"
                :placeholder="getVarPlaceholder(v)"
                @change="applyVar(v.name, ($event.target as HTMLInputElement).value)"
                class="flex-1 min-w-0 px-2 py-1 text-xs rounded border border-gray-300 font-mono bg-white outline-none focus:border-indigo-400"
              >
            </template>

            <!-- Reset button (space mode only) -->
            <button
              v-if="isSpaceMode && isOverridden(v)"
              class="text-gray-400 hover:text-red-500 bg-transparent border-none cursor-pointer p-0 shrink-0"
              title="Reset to theme default"
              @click="clearOverride(v.name)"
            >
              <div class="i-carbon-close text-sm"></div>
            </button>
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

    <!-- Color picker popover (teleported to body to avoid overflow clipping) -->
    <Teleport to="body">
      <div
        v-if="pickerVar"
        data-color-picker
        class="fixed z-[9999]"
        :style="{ top: pickerPosition.top + 'px', left: pickerPosition.left + 'px' }"
        @mousedown.stop
      >
        <ChromePicker
          :model-value="colorToHex(getVarValue(pickerVar))"
          @update:model-value="handlePickerChange(pickerVar.name, $event, applyVar)"
        />
      </div>
    </Teleport>

    <!-- Media picker modal -->
    <MediaPickerModal
      v-if="mediaPickerVar"
      @select="(url: string) => { applyVar(mediaPickerVar!, `url(${url})`); mediaPickerVar = null }"
      @close="mediaPickerVar = null"
    />
  </template>
</template>
