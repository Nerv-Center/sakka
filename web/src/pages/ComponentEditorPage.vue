<script setup lang="ts">
import { ref, computed, onMounted, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import { getComponentConfig, updateComponentConfig } from '../api/client'
import { colorToHex } from '../utils/css-vars'
import { useSaveState } from '../composables/useSaveState'
import { useColorPicker } from '../composables/useColorPicker'
import UiEditor from '../components/ui/UiEditor.vue'
import type { UiEditorGroup } from '../components/ui/UiEditor.vue'

const route = useRoute()
const router = useRouter()
const componentName = route.params.name as string

// --- State ---
const loading = ref(true)
const loadError = ref('')
const config = ref<Record<string, string>>({})
const originalConfig = ref<Record<string, string>>({})
const previewRef = ref<HTMLIFrameElement | null>(null)
const { saving, saveStatus, error: saveError, save: doSave } = useSaveState()

// --- Color picker ---
const { openPicker, togglePicker, handlePickerChange } = useColorPicker()
const pickerPosition = ref({ top: 0, left: 0 })
const pickerKey = ref<string | null>(null)

// --- Censored blur toggle ---
const censorBlurBeforeDisable = ref('1.5')
const censorBlurEnabled = computed(() => +(config.value.censor_blur ?? '1.5') !== 0)

function toggleCensorBlur(checked: boolean) {
  if (!checked) {
    const cur = config.value.censor_blur ?? '1.5'
    if (+cur > 0) censorBlurBeforeDisable.value = cur
    updateConfig('censor_blur', '0')
  } else {
    updateConfig('censor_blur', censorBlurBeforeDisable.value)
  }
}

// --- Groups (spoiler modes) ---
const GROUPS: UiEditorGroup[] = [
  { key: 'blur',   label: 'Blur',   icon: 'i-sakka-blur-lines' },
  { key: 'box',    label: 'Box',    icon: 'i-carbon-stop-filled' },
  { key: 'mosaic', label: 'Mosaic', icon: 'i-carbon-opacity' },
  { key: 'text',   label: 'Text',   icon: 'i-carbon-text-font' },
]
const activeGroup = ref('blur')

// --- Pattern CSS values (used for live preview and visual swatches) ---
const PATTERN_CSS: Record<string, string> = {
  none:       'none',
  stripes:    'repeating-linear-gradient(-45deg, transparent 0, transparent 6px, rgba(255,255,255,.2) 6px, rgba(255,255,255,.2) 8px)',
  crosshatch: 'repeating-linear-gradient(0deg, transparent 0, transparent 8px, rgba(255,255,255,.15) 8px, rgba(255,255,255,.15) 9px), repeating-linear-gradient(90deg, transparent 0, transparent 8px, rgba(255,255,255,.15) 8px, rgba(255,255,255,.15) 9px)',
  dots:       "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='12' height='12'%3E%3Ccircle cx='6' cy='6' r='2.5' fill='rgba(255,255,255,.25)'/%3E%3C/svg%3E\")",
}

function getPlaceholderImageCss(): string {
  const pattern = config.value.placeholder_pattern ?? 'none'
  const image = config.value.placeholder_image ?? ''
  if (pattern === 'image' && image) return `url("${image}")`
  return PATTERN_CSS[pattern] ?? 'none'
}

// --- Derived ---
const isDirty = computed(() =>
  JSON.stringify(config.value) !== JSON.stringify(originalConfig.value)
)
const fixtureUrl = computed(() => `/api/components/${componentName}/fixture`)

// --- Load ---
onMounted(async () => {
  try {
    const data = await getComponentConfig(componentName)
    config.value = { ...data }
    originalConfig.value = { ...data }
  } catch (e: any) {
    loadError.value = e.message || 'Failed to load component config'
  } finally {
    loading.value = false
  }
})

// --- Live preview injection ---
function injectVar(cssVarName: string, value: string) {
  postToPreview({ type: 'set-css-var', name: cssVarName, value })
}

function postToPreview(msg: object) {
  try {
    previewRef.value?.contentWindow?.postMessage(msg, '*')
  } catch {
    // cross-origin or not ready
  }
}

watch(activeGroup, (mode) => postToPreview({ type: 'highlight', mode }))

function updateConfig(key: string, value: string) {
  config.value = { ...config.value, [key]: value }

  const cssVarMap: Record<string, string> = {
    blur_amount:    `--spoiler-blur`,
    placeholder_bg: `--spoiler-placeholder-bg`,
    placeholder_fg: `--spoiler-placeholder-fg`,
  }
  const varName = cssVarMap[key]
  if (varName) {
    injectVar(varName, key === 'blur_amount' ? `${value}px` : value)
  }
  if (key === 'mosaic_block_size') {
    postToPreview({ type: 'set-mosaic', size: value })
  }
  if (key === 'censor_blur') {
    postToPreview({ type: 'set-censor-blur', value })
  }
  if (key === 'reveal_label') {
    postToPreview({ type: 'set-label-text', text: value })
  }
  if (key === 'placeholder_pattern' || key === 'placeholder_image') {
    injectVar('--spoiler-placeholder-image', getPlaceholderImageCss())
  }
}

// --- Color picker ---
function openColorPickerAt(key: string, event: MouseEvent) {
  pickerKey.value = key
  const el = event.currentTarget as HTMLElement
  const rect = el.getBoundingClientRect()
  const pickerHeight = 230
  const fitsBelow = rect.bottom + pickerHeight + 8 < window.innerHeight
  pickerPosition.value = {
    top: fitsBelow ? rect.bottom + 4 : rect.top - pickerHeight - 4,
    left: rect.left,
  }
  togglePicker(key)
}

// --- Reset / save ---
function resetAll() {
  config.value = { ...originalConfig.value }
  const cssVarMap: Record<string, [string, boolean]> = {
    blur_amount:    [`--spoiler-blur`, true],
    placeholder_bg: [`--spoiler-placeholder-bg`, false],
    placeholder_fg: [`--spoiler-placeholder-fg`, false],
  }
  for (const [key, [varName, isBlur]] of Object.entries(cssVarMap)) {
    const val = originalConfig.value[key]
    if (val !== undefined) injectVar(varName, isBlur ? `${val}px` : val)
  }
  const mosaicSize = originalConfig.value.mosaic_block_size
  if (mosaicSize !== undefined) postToPreview({ type: 'set-mosaic', size: mosaicSize })
  const censorBlur = originalConfig.value.censor_blur
  if (censorBlur !== undefined) postToPreview({ type: 'set-censor-blur', value: censorBlur })
  const label = originalConfig.value.reveal_label
  if (label !== undefined) postToPreview({ type: 'set-label-text', text: label })
  injectVar('--spoiler-placeholder-image', getPlaceholderImageCss())
}

function save() {
  doSave(async () => {
    await updateComponentConfig(componentName, config.value)
    originalConfig.value = { ...config.value }
  })
}

// --- Custom media picker (preview bar) ---
function onCustomImage(e: Event) {
  const file = (e.target as HTMLInputElement).files?.[0]
  if (!file) return
  const reader = new FileReader()
  reader.onload = () => postToPreview({ type: 'set-image', src: reader.result as string })
  reader.readAsDataURL(file)
  ;(e.target as HTMLInputElement).value = ''
}

function onCustomVideo(e: Event) {
  const file = (e.target as HTMLInputElement).files?.[0]
  if (!file) return
  postToPreview({ type: 'set-video', src: URL.createObjectURL(file) })
  ;(e.target as HTMLInputElement).value = ''
}

// --- Pattern image upload ---
function onPatternImage(e: Event) {
  const file = (e.target as HTMLInputElement).files?.[0]
  if (!file) return
  const reader = new FileReader()
  reader.onload = () => {
    const dataUrl = reader.result as string
    config.value = { ...config.value, placeholder_pattern: 'image', placeholder_image: dataUrl }
    injectVar('--spoiler-placeholder-image', `url("${dataUrl}")`)
  }
  reader.readAsDataURL(file)
  ;(e.target as HTMLInputElement).value = ''
}

function clearPatternImage() {
  updateConfig('placeholder_image', '')
  updateConfig('placeholder_pattern', 'none')
}

// Called by the iframe's @load event (initial load + after refreshPreview).
function onPreviewLoad() {
  const cssVarMap: Record<string, [string, boolean]> = {
    blur_amount:    [`--spoiler-blur`, true],
    placeholder_bg: [`--spoiler-placeholder-bg`, false],
    placeholder_fg: [`--spoiler-placeholder-fg`, false],
  }
  for (const [key, [varName, isBlur]] of Object.entries(cssVarMap)) {
    const val = config.value[key]
    if (val !== undefined) injectVar(varName, isBlur ? `${val}px` : val)
  }
  const mosaicSize = config.value.mosaic_block_size
  if (mosaicSize !== undefined) postToPreview({ type: 'set-mosaic', size: mosaicSize })
  const censorBlur = config.value.censor_blur
  if (censorBlur !== undefined) postToPreview({ type: 'set-censor-blur', value: censorBlur })
  const label = config.value.reveal_label
  if (label !== undefined) postToPreview({ type: 'set-label-text', text: label })
  injectVar('--spoiler-placeholder-image', getPlaceholderImageCss())
  postToPreview({ type: 'highlight', mode: activeGroup.value })
}

function refreshPreview() {
  const iframe = previewRef.value
  if (!iframe) return
  iframe.src = iframe.src
}

// Component display name (capitalize first letter)
const componentLabel = computed(() =>
  componentName.charAt(0).toUpperCase() + componentName.slice(1)
)
</script>

<template>
  <!-- Loading -->
  <template v-if="loading">
    <div class="px-8 py-5 bg-white border-b border-gray-200 shrink-0">
      <h1 class="text-xl font-semibold text-gray-900">Loading...</h1>
    </div>
    <div class="flex-1 flex items-center justify-center">
      <span class="text-sm text-gray-400">Loading component...</span>
    </div>
  </template>

  <template v-else>
    <!-- Load error banner -->
    <div v-if="loadError" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 shrink-0">
      {{ loadError }}
    </div>

    <!-- Save error banner -->
    <div v-if="saveError" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 flex items-center gap-2 shrink-0">
      {{ saveError }}
      <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="saveError = ''">dismiss</button>
    </div>

    <UiEditor
      :groups="GROUPS"
      v-model:activeGroup="activeGroup"
      :is-dirty="isDirty"
      :saving="saving"
      :save-status="saveStatus"
      @save="save"
      @reset="resetAll"
      @refresh-preview="refreshPreview"
    >
      <template #toolbar-start>
        <button
          class="text-sm text-gray-500 hover:text-gray-900 bg-transparent border-none cursor-pointer flex items-center gap-1 px-2 py-1 rounded hover:bg-gray-100 transition-colors"
          @click="router.push('/components')"
        >
          <div class="i-carbon-arrow-left text-base"></div>
          Components
        </button>
        <span class="text-sm font-semibold text-gray-900">{{ componentLabel }}</span>
      </template>

      <template #preview>
        <div class="shrink-0 flex items-center gap-3 px-3 py-1.5 bg-gray-50 border-b border-gray-100 text-xs text-gray-400">
          <span>Preview media</span>
          <label class="flex items-center gap-1 text-gray-500 hover:text-gray-800 cursor-pointer">
            <div class="i-carbon-image text-sm"></div>
            Image
            <input type="file" accept="image/*" class="hidden" @change="onCustomImage">
          </label>
          <label class="flex items-center gap-1 text-gray-500 hover:text-gray-800 cursor-pointer">
            <div class="i-carbon-video text-sm"></div>
            Video
            <input type="file" accept="video/*" class="hidden" @change="onCustomVideo">
          </label>
        </div>
        <iframe
          ref="previewRef"
          :src="fixtureUrl"
          sandbox="allow-scripts"
          class="flex-1 w-full border-none bg-white"
          @load="onPreviewLoad"
        ></iframe>
      </template>

      <template #config>
        <template v-if="componentName === 'spoiler'">

          <!-- Blur mode -->
          <template v-if="activeGroup === 'blur'">
            <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
              <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Blur amount</label>
              <input
                type="range"
                min="1" max="30"
                :value="config.blur_amount ?? '10'"
                class="flex-1 accent-indigo-500"
                @input="updateConfig('blur_amount', ($event.target as HTMLInputElement).value)"
              />
              <span class="text-xs text-gray-500 w-10 text-right tabular-nums">
                {{ config.blur_amount ?? '10' }}px
              </span>
            </div>
          </template>

          <!-- Box mode -->
          <template v-if="activeGroup === 'box'">
            <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
              <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Overlay background</label>
              <button
                class="w-6 h-6 rounded border border-gray-300 shrink-0 cursor-pointer"
                :style="{ background: config.placeholder_bg ?? '#111111' }"
                @click="openColorPickerAt('placeholder_bg', $event)"
              ></button>
              <span class="text-xs text-gray-500 font-mono">{{ config.placeholder_bg ?? '#111111' }}</span>
            </div>
            <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
              <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Overlay text color</label>
              <button
                class="w-6 h-6 rounded border border-gray-300 shrink-0 cursor-pointer"
                :style="{ background: config.placeholder_fg ?? '#ffffff' }"
                @click="openColorPickerAt('placeholder_fg', $event)"
              ></button>
              <span class="text-xs text-gray-500 font-mono">{{ config.placeholder_fg ?? '#ffffff' }}</span>
            </div>

            <!-- Pattern selector -->
            <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
              <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Pattern</label>
              <div class="flex gap-1.5 items-center">
                <!-- Solid / pattern swatches -->
                <button
                  v-for="pat in ['none', 'stripes', 'crosshatch', 'dots']"
                  :key="pat"
                  class="w-8 h-8 rounded border-2 cursor-pointer shrink-0 overflow-hidden"
                  :class="(config.placeholder_pattern ?? 'none') === pat ? 'border-indigo-500' : 'border-gray-300 hover:border-gray-400'"
                  :title="pat"
                  :style="{
                    background: config.placeholder_bg ?? '#111111',
                    backgroundImage: PATTERN_CSS[pat],
                  }"
                  @click="updateConfig('placeholder_pattern', pat)"
                >
                  <span
                    v-if="pat === 'none'"
                    class="flex items-center justify-center h-full text-[9px] font-medium"
                    :style="{ color: config.placeholder_fg ?? '#ffffff' }"
                  >—</span>
                </button>

                <!-- Custom image swatch -->
                <label
                  class="w-8 h-8 rounded border-2 cursor-pointer shrink-0 overflow-hidden flex items-center justify-center relative"
                  :class="(config.placeholder_pattern ?? 'none') === 'image' ? 'border-indigo-500' : 'border-gray-300 hover:border-gray-400'"
                  :style="(config.placeholder_pattern ?? 'none') === 'image' && config.placeholder_image
                    ? { backgroundImage: `url('${config.placeholder_image}')`, backgroundSize: 'cover', background: '' }
                    : { background: config.placeholder_bg ?? '#111111' }"
                  title="Custom image"
                >
                  <div class="i-carbon-image text-[11px]" :style="{ color: config.placeholder_fg ?? '#ffffff' }"></div>
                  <input type="file" accept="image/*" class="hidden" @change="onPatternImage">
                </label>

                <button
                  v-if="(config.placeholder_pattern ?? 'none') === 'image' && config.placeholder_image"
                  class="text-xs text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer ml-1"
                  @click="clearPatternImage"
                >Clear</button>
              </div>
            </div>
          </template>

          <!-- Text settings -->
          <template v-if="activeGroup === 'text'">
            <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
              <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Reveal label</label>
              <input
                type="text"
                :value="config.reveal_label ?? '⚠ Spoiler — click to reveal'"
                class="flex-1 text-xs px-2 py-1 rounded border border-gray-300 bg-white outline-none focus:border-indigo-400"
                placeholder="⚠ Spoiler — click to reveal"
                maxlength="200"
                @input="updateConfig('reveal_label', ($event.target as HTMLInputElement).value)"
              />
            </div>
          </template>

          <!-- Mosaic mode -->
          <template v-if="activeGroup === 'mosaic'">
            <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
              <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Block size</label>
              <input
                type="range"
                min="4" max="40" step="2"
                :value="config.mosaic_block_size ?? '10'"
                class="flex-1 accent-indigo-500"
                @input="updateConfig('mosaic_block_size', ($event.target as HTMLInputElement).value)"
              />
              <span class="text-xs text-gray-500 w-10 text-right tabular-nums">
                {{ config.mosaic_block_size ?? '10' }}px
              </span>
            </div>
            <div class="flex items-center gap-4 py-2 border-b border-gray-100 last:border-0">
              <label class="text-xs font-medium text-gray-600 w-32 shrink-0">Censored blur</label>
              <input
                type="checkbox"
                class="shrink-0 cursor-pointer"
                :checked="censorBlurEnabled"
                @change="toggleCensorBlur(($event.target as HTMLInputElement).checked)"
              />
              <template v-if="censorBlurEnabled">
                <input
                  type="range"
                  min="0.5" max="8" step="0.5"
                  :value="config.censor_blur ?? '1.5'"
                  class="flex-1 accent-indigo-500"
                  @input="updateConfig('censor_blur', ($event.target as HTMLInputElement).value)"
                />
                <span class="text-xs text-gray-500 w-10 text-right tabular-nums">
                  {{ config.censor_blur ?? '1.5' }}px
                </span>
              </template>
              <span v-else class="text-xs text-gray-400">disabled</span>
            </div>
          </template>
        </template>
      </template>
    </UiEditor>

    <!-- Color picker popover -->
    <Teleport to="body">
      <div
        v-if="openPicker && pickerKey"
        data-color-picker
        class="fixed z-[9999]"
        :style="{ top: pickerPosition.top + 'px', left: pickerPosition.left + 'px' }"
        @mousedown.stop
      >
        <ChromePicker
          :model-value="colorToHex(config[pickerKey] ?? '#000000')"
          @update:model-value="handlePickerChange(pickerKey!, $event, updateConfig)"
        />
      </div>
    </Teleport>
  </template>
</template>
