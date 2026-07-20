<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { useRoute } from 'vue-router'
import { getComponentConfig, updateComponentConfig } from '@/api/client'
import type { ComponentConfigState } from '@/api/client'
import { useSaveState } from '@/composables/useSaveState'
import { usePageLoad } from '@/composables/usePageLoad'
import UiEditor from '@/components/ui/UiEditor.vue'
import EditorToolbarNav from '@/components/ui/EditorToolbarNav.vue'
import { EDITORS } from '@/components/component-editors'
import CardStyleLibrary from '@/components/cards/CardStyleLibrary.vue'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()

const route = useRoute()
const componentName = route.params.name as string
const themeSlug = computed(() => (route.params.slug as string) || 'vanilla-base')
const editor = EDITORS[componentName]

// --- State ---
const loadError = ref('')
const config = ref<Record<string, string>>({})
const originalConfig = ref<Record<string, string>>({})
// The cascade: where each value comes from + what reset restores. Values are
// always 'instance' | 'theme' | 'builtin' at runtime (see chipLabel below).
const sources = ref<Record<string, string>>({})
const inherited = ref<Record<string, string>>({})
const pendingResets = ref<Set<string>>(new Set())
const previewRef = ref<HTMLIFrameElement | null>(null)
const { saving, saveStatus, error: saveError, save: doSave } = useSaveState()

const activeGroup = ref(editor?.groups[0]?.key ?? '')
const isDirty = computed(() =>
  pendingResets.value.size > 0
  || JSON.stringify(config.value) !== JSON.stringify(originalConfig.value)
)
const fixtureUrl = computed(() => `/api/components/${componentName}/fixture`)
const componentLabel = computed(() =>
  componentName.charAt(0).toUpperCase() + componentName.slice(1)
)
// Back to wherever this editor was opened from: the per-theme workspace list
// when mounted under /admin/themes/{slug}/components/*, else the first-class
// /admin/components list (NOT /themes — that was the pre-first-class target,
// which dumped the no-slug case on the themes page).
const backTo = computed(() =>
  route.params.slug ? `/admin/themes/${route.params.slug}/components` : '/admin/components'
)

// --- Load ---
function applyState(st: ComponentConfigState) {
  config.value = { ...st.values }
  originalConfig.value = { ...st.values }
  sources.value = st.sources
  inherited.value = st.inherited
  pendingResets.value = new Set()
}

const { loading } = usePageLoad(async () => {
  applyState(await getComponentConfig(componentName, themeSlug.value))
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
  // Editing a key after marking it for reset turns it back into an override.
  if (pendingResets.value.has(key)) {
    pendingResets.value.delete(key)
    pendingResets.value = new Set(pendingResets.value)
  }
  config.value = { ...config.value, [key]: value }
  editor?.onConfigChange(key, value, config.value, postToPreview, injectVar)
}

function resetAll() {
  config.value = { ...originalConfig.value }
  pendingResets.value = new Set()
  editor?.syncPreview(originalConfig.value, postToPreview, injectVar)
}

// --- Cascade panel ---
function chipLabel(key: string): string {
  if (pendingResets.value.has(key)) return t('pages.componentEditorPage.chipWillInherit', { val: inherited.value[key] ?? '' })
  const s = sources.value[key]
  if (s === 'instance') return t('pages.componentEditorPage.chipOverridden')
  if (s === 'theme') return t('pages.componentEditorPage.chipTheme', { val: inherited.value[key] ?? '' })
  return t('pages.componentEditorPage.chipDefault')
}
function isOverridden(key: string): boolean {
  return !pendingResets.value.has(key) && sources.value[key] === 'instance'
}
function resetKey(key: string) {
  pendingResets.value.add(key)
  pendingResets.value = new Set(pendingResets.value)
  const inheritedValue = inherited.value[key] ?? ''
  config.value = { ...config.value, [key]: inheritedValue }
  editor?.onConfigChange(key, inheritedValue, config.value, postToPreview, injectVar)
}

function save() {
  doSave(async () => {
    const set: Record<string, string> = {}
    for (const [key, value] of Object.entries(config.value)) {
      if (!pendingResets.value.has(key) && value !== originalConfig.value[key]) {
        set[key] = value
      }
    }
    const st = await updateComponentConfig(
      componentName,
      { set, reset: [...pendingResets.value] },
      themeSlug.value,
    )
    applyState(st)
  })
}

function onPreviewLoad() {
  editor?.syncPreview(config.value, postToPreview, injectVar)
  editor?.onGroupChange?.(activeGroup.value, postToPreview, injectVar)
}

function refreshPreview() {
  const iframe = previewRef.value
  if (!iframe) return
  const src = iframe.src
  iframe.src = src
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
      <h1 class="text-xl font-semibold text-admin-fg">{{ t('pages.componentEditorPage.loading') }}</h1>
    </div>
    <div class="flex-1 flex items-center justify-center">
      <span class="text-sm text-admin-muted">{{ t('pages.componentEditorPage.loadingComponent') }}</span>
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
      <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="saveError = ''">{{ t('pages.componentEditorPage.dismiss') }}</button>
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
        <EditorToolbarNav :back-label="t('pages.componentEditorPage.backLabelComponents')" :back-to="backTo" :title="componentLabel" />
      </template>

      <template #preview>
        <div v-if="componentName === 'spoiler'" class="shrink-0 flex items-center gap-3 px-3 py-1.5 bg-admin-surface border-b border-admin-border text-xs text-admin-muted">
          <span>{{ t('pages.componentEditorPage.previewMedia') }}</span>
          <label class="flex items-center gap-1 text-admin-muted hover:text-admin-fg cursor-pointer">
            <div class="i-carbon-image text-sm"></div>
            {{ t('pages.componentEditorPage.image') }}
            <input type="file" accept="image/*" class="hidden" @change="onCustomImage">
          </label>
          <label class="flex items-center gap-1 text-admin-muted hover:text-admin-fg cursor-pointer">
            <div class="i-carbon-video text-sm"></div>
            {{ t('pages.componentEditorPage.video') }}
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
          :theme="themeSlug"
          @update="updateConfig"
        />

        <!-- Style library — tile grid of all [cards.*] styles in the theme,
             with Edit / Duplicate / New affordances. Cards component only. -->
        <template v-if="componentName === 'cards'">
          <div class="cascade-panel">
            <div class="cascade-title">{{ t('pages.componentEditorPage.styleLibrary') }}</div>
            <CardStyleLibrary :theme="themeSlug" />
          </div>
        </template>

        <!-- Inheritance — the cascade made visible: every key shows where its
             value comes from, with reset back to the theme/builtin default.
             Renders for ALL components, including ones without a dedicated
             editor module (shape, buttons). -->
        <div class="cascade-panel" data-testid="component-cascade-panel">
          <div class="cascade-title">{{ t('pages.componentEditorPage.inheritance') }}</div>
          <div v-for="(src, key) in sources" :key="key" class="cascade-row">
            <span class="cascade-key">{{ key }}</span>
            <span class="cascade-val">{{ config[key] }}</span>
            <span class="src-chip" :class="isOverridden(key) ? 'src-over' : 'src-inherit'">{{ chipLabel(key) }}</span>
            <button v-if="isOverridden(key)" class="src-reset" @click="resetKey(key)">{{ t('pages.componentEditorPage.reset') }}</button>
          </div>
        </div>
      </template>
    </UiEditor>
  </template>
</template>

<style scoped>
.cascade-panel {
  margin-top: 1.25rem;
  border-top: 1px solid var(--admin-border, #e5e7eb);
  padding-top: 0.85rem;
}
.cascade-title {
  font-size: 0.65rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--admin-muted, #6b7280);
  margin-bottom: 0.5rem;
}
.cascade-row {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.25rem 0;
  font-size: 0.75rem;
}
.cascade-key {
  font-family: ui-monospace, monospace;
  color: var(--admin-muted, #6b7280);
  min-width: 7.5rem;
}
.cascade-val {
  color: var(--admin-fg, #374151);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 9rem;
}
.src-chip {
  font-size: 0.6rem;
  font-weight: 700;
  padding: 1px 7px;
  border-radius: 999px;
  margin-left: auto;
  white-space: nowrap;
}
.src-inherit { background: #e8f3ec; color: #2e7d4f; }
.src-over { background: #fdf3d8; color: #9a6700; }
.src-reset {
  font-size: 0.65rem;
  color: #b4540a;
  background: none;
  border: 1px solid currentColor;
  border-radius: 6px;
  padding: 1px 7px;
  cursor: pointer;
  white-space: nowrap;
}
</style>
