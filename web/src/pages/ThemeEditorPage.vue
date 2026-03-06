<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import {
  getThemeFile, updateThemeFile, triggerBuild,
} from '../api/client'
import { parseCssVars, classifyValue, colorToHex, RANGE_META, VAR_GROUPS } from '../utils/css-vars'
import type { BaseCssVar } from '../utils/css-vars'
import { useSaveState } from '../composables/useSaveState'
import { useColorPicker } from '../composables/useColorPicker'
import MediaPickerModal from '../components/MediaPickerModal.vue'
import VarFieldList from '../components/theme/VarFieldList.vue'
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
    const styleFile = await getThemeFile(themeSlug, 'static/style.css')

    fileContent.value = styleFile.content
    originalContent.value = styleFile.content
    cssVars.value = parseCssVars(styleFile.content)

    previewUrl.value = '/'
  } catch (e: any) {
    error.value = e.message || 'Failed to load theme'
  } finally {
    loading.value = false
  }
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
}

// --- Reset to saved state ---
function resetAll() {
  fileContent.value = originalContent.value
  cssVars.value = parseCssVars(originalContent.value)
  for (const v of cssVars.value) {
    injectCssVar(v.name, v.value)
  }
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
    for (const v of cssVars.value) {
      injectCssVar(v.name, v.value)
    }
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
        <VarFieldList
          :vars="activeGroupVars"
          :read-only="isReadOnly"
          :has-deco-image="hasDecoImage"
          @update="updateCssVar"
          @pick-color="openPickerAt"
          @pick-image="mediaPickerVar = $event"
        />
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
