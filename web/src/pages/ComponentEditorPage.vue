<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { useRoute } from 'vue-router'
import { getComponentConfig, updateComponentConfig } from '@/api/client'
import { useSaveState } from '@/composables/useSaveState'
import { usePageLoad } from '@/composables/usePageLoad'
import UiEditor from '@/components/ui/UiEditor.vue'
import EditorToolbarNav from '@/components/ui/EditorToolbarNav.vue'
import { EDITORS } from '@/components/component-editors'

const route = useRoute()
const componentName = route.params.name as string
const themeSlug = computed(() => (route.params.slug as string) || 'vanilla-base')
const editor = EDITORS[componentName]

// --- State ---
const loadError = ref('')
const config = ref<Record<string, string>>({})
const originalConfig = ref<Record<string, string>>({})
const previewRef = ref<HTMLIFrameElement | null>(null)
const { saving, saveStatus, error: saveError, save: doSave } = useSaveState()

const activeGroup = ref(editor?.groups[0]?.key ?? '')
const isDirty = computed(() =>
  JSON.stringify(config.value) !== JSON.stringify(originalConfig.value)
)
const fixtureUrl = computed(() => `/api/components/${componentName}/fixture`)
const componentLabel = computed(() =>
  componentName.charAt(0).toUpperCase() + componentName.slice(1)
)
const backTo = computed(() =>
  route.params.slug ? `/themes/${route.params.slug}/components` : '/themes'
)

// --- Load ---
const { loading } = usePageLoad(async () => {
  const data = await getComponentConfig(componentName, themeSlug.value)
  config.value = { ...data }
  originalConfig.value = { ...data }
}, loadError)

// --- Preview bridge ---
function postToPreview(msg: object) {
  try {
    previewRef.value?.contentWindow?.postMessage(msg, '*')
  } catch {
    // cross-origin or not ready
  }
}

function injectVar(name: string, value: string) {
  postToPreview({ type: 'set-css-var', name, value })
}

watch(activeGroup, (group) => {
  editor?.onGroupChange?.(group, postToPreview, injectVar)
})

// --- Config updates (delegated to editor module) ---
function updateConfig(key: string, value: string) {
  config.value = { ...config.value, [key]: value }
  editor?.onConfigChange(key, value, config.value, postToPreview, injectVar)
}

function resetAll() {
  config.value = { ...originalConfig.value }
  editor?.syncPreview(originalConfig.value, postToPreview, injectVar)
}

function save() {
  doSave(async () => {
    await updateComponentConfig(componentName, config.value, themeSlug.value)
    originalConfig.value = { ...config.value }
  })
}

function onPreviewLoad() {
  editor?.syncPreview(config.value, postToPreview, injectVar)
  editor?.onGroupChange?.(activeGroup.value, postToPreview, injectVar)
}

function refreshPreview() {
  const iframe = previewRef.value
  if (!iframe) return
  iframe.src = iframe.src
}

// --- Preview media picker ---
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
</script>

<template>
  <!-- Loading -->
  <template v-if="loading">
    <div class="px-8 py-5 bg-admin-surface border-b border-admin-border shrink-0">
      <h1 class="text-xl font-semibold text-admin-fg">Loading...</h1>
    </div>
    <div class="flex-1 flex items-center justify-center">
      <span class="text-sm text-admin-muted">Loading component...</span>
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
      :groups="editor?.groups ?? []"
      v-model:activeGroup="activeGroup"
      :is-dirty="isDirty"
      :saving="saving"
      :save-status="saveStatus"
      @save="save"
      @reset="resetAll"
      @refresh-preview="refreshPreview"
    >
      <template #toolbar-start>
        <EditorToolbarNav back-label="Components" :back-to="backTo" :title="componentLabel" />
      </template>

      <template #preview>
        <div v-if="componentName === 'spoiler'" class="shrink-0 flex items-center gap-3 px-3 py-1.5 bg-admin-surface border-b border-admin-border text-xs text-admin-muted">
          <span>Preview media</span>
          <label class="flex items-center gap-1 text-admin-muted hover:text-admin-fg cursor-pointer">
            <div class="i-carbon-image text-sm"></div>
            Image
            <input type="file" accept="image/*" class="hidden" @change="onCustomImage">
          </label>
          <label class="flex items-center gap-1 text-admin-muted hover:text-admin-fg cursor-pointer">
            <div class="i-carbon-video text-sm"></div>
            Video
            <input type="file" accept="video/*" class="hidden" @change="onCustomVideo">
          </label>
        </div>
        <!-- theme-token-allow: fixture iframe renders the blog component on a literal white canvas -->
        <iframe ref="previewRef" :src="fixtureUrl" sandbox="allow-scripts" class="flex-1 w-full border-none bg-white" @load="onPreviewLoad"></iframe>
      </template>

      <template #config>
        <component
          :is="editor?.component"
          :config="config"
          :active-group="activeGroup"
          @update="updateConfig"
        />
      </template>
    </UiEditor>
  </template>
</template>
