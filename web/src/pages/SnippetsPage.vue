<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSettings, patchInstanceSettings, waitForBuild } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useSaveState } from '@/composables/useSaveState'
import PageHeader from '@/components/ui/PageHeader.vue'
import PublishState from '@/components/ui/PublishState.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import BaseModal from '@/components/ui/BaseModal.vue'
import type { CustomSnippet } from '@/api/types'
import placementMessages from '@/i18n/locales/snippet-placement.en.json'
import pageEditorMessages from '@/i18n/locales/page-editor.en.json'

type PlacedSnippet = CustomSnippet & { placement?: 'site' | 'pages' }

const { t } = useI18n()
// One local scope: a second local useI18n call in the same component breaks it.
const { t: localText } = useI18n<{ message: typeof placementMessages & typeof pageEditorMessages }, 'en'>({ useScope: 'local', messages: { en: { ...placementMessages, ...pageEditorMessages } } })
const placementText = localText
const publishText = localText

const snippets = ref<PlacedSnippet[]>([])
const originalJson = ref('[]')
const allowCustomJs = ref(false)
const filterType = ref<'all' | 'css' | 'js'>('all')

// Editor modal state
const editing = ref<PlacedSnippet | null>(null)
const editName = ref('')
const editType = ref<'css' | 'js'>('css')
const editCode = ref('')
const editPlacement = ref<'site' | 'pages'>('site')

const loadError = ref('')
const { saving, saveStatus, error: saveError, save: doSave } = useSaveState()

const isDirty = computed(() => JSON.stringify(snippets.value) !== originalJson.value)

const { loading } = usePageLoad(async () => {
  const settings = await getSettings()
  const raw = settings.runtime_settings['site.custom_snippets'] ?? '[]'
  try {
    snippets.value = JSON.parse(raw)
  } catch {
    snippets.value = []
  }
  originalJson.value = JSON.stringify(snippets.value)
  allowCustomJs.value = settings.config.allow_custom_js
}, loadError)

const filteredSnippets = computed(() => {
  if (filterType.value === 'all') return snippets.value
  return snippets.value.filter(s => s.type === filterType.value)
})

const cssCount = computed(() => snippets.value.filter(s => s.type === 'css').length)
const jsCount = computed(() => snippets.value.filter(s => s.type === 'js').length)

function addSnippet() {
  const type: 'css' | 'js' = filterType.value === 'js' ? 'js' : 'css'
  const s: PlacedSnippet = {
    id: crypto.randomUUID(),
    name: '',
    type,
    code: '',
    enabled: true,
    sort_order: snippets.value.length,
    placement: 'site',
  }
  snippets.value.push(s)
  openEditor(s)
}

function openEditor(s: PlacedSnippet) {
  editing.value = s
  editName.value = s.name
  editType.value = s.type
  editCode.value = s.code
  editPlacement.value = s.placement ?? 'site'
}

function saveEditor() {
  if (!editing.value) return
  const s = snippets.value.find(x => x.id === editing.value!.id)
  if (s) {
    s.name = editName.value
    s.type = editType.value
    s.code = editCode.value
    s.placement = editType.value === 'js' ? editPlacement.value : 'site'
  }
  editing.value = null
}

function cancelEditor() {
  if (editing.value && !editing.value.code && !editCode.value) {
    snippets.value = snippets.value.filter(s => s.id !== editing.value!.id)
  }
  editing.value = null
}

function duplicateSnippet(s: PlacedSnippet) {
  const copy: PlacedSnippet = {
    ...s,
    id: crypto.randomUUID(),
    name: s.name + ' (copy)',
    sort_order: snippets.value.length,
  }
  snippets.value.push(copy)
}

function deleteSnippet(id: string) {
  snippets.value = snippets.value.filter(s => s.id !== id)
}

// Drag reorder
const dragIdx = ref<number | null>(null)

function onDragStart(idx: number, e: DragEvent) {
  dragIdx.value = idx
  if (e.dataTransfer) {
    e.dataTransfer.effectAllowed = 'move'
    e.dataTransfer.setData('text/plain', '')
  }
}

function onDragOver(idx: number, e: DragEvent) {
  e.preventDefault()
  if (dragIdx.value === null || dragIdx.value === idx) return
  const item = filteredSnippets.value[dragIdx.value]!
  const fromReal = snippets.value.indexOf(item)
  const toItem = filteredSnippets.value[idx]!
  const toReal = snippets.value.indexOf(toItem)
  if (fromReal < 0 || toReal < 0) return
  snippets.value.splice(fromReal, 1)
  snippets.value.splice(toReal, 0, item)
  snippets.value.forEach((s, i) => s.sort_order = i)
  dragIdx.value = idx
}

function onDragEnd() {
  dragIdx.value = null
}

function save() {
  doSave(async () => {
    // The save starts the rebuild; wait for that one rather than start another.
    // Edits made while it runs are not part of what was sent.
    const sent = JSON.stringify(snippets.value)
    const { build_id } = await patchInstanceSettings({ 'site.custom_snippets': sent })
    if (build_id) await waitForBuild(build_id)
    originalJson.value = sent
  })
}
</script>

<template>
  <!-- Loading -->
  <template v-if="loading">
    <PageHeader :title="t('pages.snippetsPage.title')" />
    <div class="flex-1 flex items-center justify-center">
      <LoadingPlaceholder :text="t('pages.snippetsPage.loading')" />
    </div>
  </template>

  <template v-else>
    <PageHeader :title="t('pages.snippetsPage.title')">
      <template #actions>
        <PublishState class="mr-2" :dirty="isDirty" :failed="saveStatus === 'error'" />
        <button
          class="btn-primary text-xs"
          :disabled="!isDirty || saving"
          @click="save"
        >
          {{ saving ? publishText('publishing') : publishText('publish') }}
        </button>
      </template>
    </PageHeader>

    <div class="flex-1 overflow-y-auto">
      <div class="max-w-2xl mx-auto px-6 py-5">
        <ErrorBanner v-if="loadError" :message="loadError" @dismiss="loadError = ''" />
        <ErrorBanner v-if="saveError" :message="saveError" @dismiss="saveError = ''" />

        <!-- JS warning -->
        <div v-if="allowCustomJs" class="px-3 py-2 mb-3 rounded text-xs bg-amber-50 text-amber-700 border border-amber-200 leading-relaxed">
          <strong>{{ t('pages.snippetsPage.jsWarningTitle') }}</strong>
          {{ t('pages.snippetsPage.jsWarningBody') }}
        </div>

        <!-- Filter tabs -->
        <div class="flex border-b border-admin-border mb-4">
          <button
            v-for="tab in (['all', 'css', 'js'] as const)"
            :key="tab"
            class="px-3 py-2 text-xs font-semibold border-b-2 transition-colors bg-transparent border-none cursor-pointer"
            :class="filterType === tab
              ? 'text-admin-accent border-b-admin-accent!'
              : 'text-admin-muted border-b-transparent hover:text-admin-muted'"
            @click="filterType = tab"
          >
            {{ tab === 'all' ? t('pages.snippetsPage.tabAll') : tab.toUpperCase() }}
            <span
              class="ml-1 inline-flex items-center justify-center min-w-[18px] h-[18px] px-1 text-[10px] font-bold rounded-full"
              :class="filterType === tab ? 'bg-admin-accent-soft text-admin-accent' : 'bg-admin-surface text-admin-muted'"
            >{{ tab === 'all' ? snippets.length : tab === 'css' ? cssCount : jsCount }}</span>
          </button>
        </div>

        <!-- Snippet list -->
        <div v-if="filteredSnippets.length" class="flex flex-col gap-1.5">
          <div
            v-for="(s, idx) in filteredSnippets"
            :key="s.id"
            class="flex items-center gap-3 px-3 py-2.5 bg-admin-surface border border-admin-border rounded-lg cursor-pointer transition-all hover:border-admin-accent hover:shadow-sm"
            :class="{ 'opacity-45': !s.enabled }"
            draggable="true"
            @dragstart="onDragStart(idx, $event)"
            @dragover="onDragOver(idx, $event)"
            @dragend="onDragEnd"
            @click="openEditor(s)"
          >
            <span class="text-admin-muted text-xs cursor-grab select-none" @click.stop>⠿</span>

            <div @click.stop>
              <ToggleSwitch v-model="s.enabled" />
            </div>

            <div class="flex-1 min-w-0">
              <div class="flex items-center gap-2">
                <span class="text-sm font-semibold text-admin-fg truncate">{{ s.name || t('pages.snippetsPage.untitled') }}</span>
                <span
                  class="px-1.5 py-px text-[10px] font-bold uppercase rounded"
                  :class="s.type === 'css' ? 'bg-blue-50 text-blue-600' : 'bg-amber-50 text-amber-600' /* theme-token-allow: snippet-type palette */"
                >{{ s.type }}</span>
                <span v-if="s.type === 'js'" class="text-xs text-admin-muted">{{ placementText(s.placement === 'pages' ? 'selectedPages' : 'siteWide') }}</span>
              </div>
              <div v-if="s.code" class="text-xs text-admin-muted truncate mt-0.5 font-mono">
                {{ s.code.split('\n')[0]!.slice(0, 60) }}
              </div>
            </div>

            <div class="flex gap-0.5 shrink-0" @click.stop>
              <button class="icon-btn" :title="t('pages.snippetsPage.duplicate')" @click="duplicateSnippet(s)">
                <div class="i-carbon-copy text-sm"></div>
              </button>
              <button class="icon-btn text-admin-muted hover:text-red-500!" :title="t('pages.snippetsPage.delete')" @click="deleteSnippet(s.id)">
                <div class="i-carbon-trash-can text-sm"></div>
              </button>
            </div>
          </div>
        </div>

        <!-- Empty state -->
        <div v-else class="text-center py-10 text-admin-muted">
          <div class="i-carbon-code block text-3xl mx-auto mb-2 opacity-40"></div>
          <p class="text-sm">{{ filterType === 'all' ? t('pages.snippetsPage.emptyAll') : t('pages.snippetsPage.emptyType', { type: filterType.toUpperCase() }) }}</p>
        </div>

        <!-- Add button -->
        <button
          class="w-full mt-2 py-2 border border-dashed border-admin-border rounded-lg bg-transparent text-admin-muted text-sm font-medium cursor-pointer transition-colors hover:border-admin-accent hover:text-admin-accent"
          @click="addSnippet"
        >
          <span class="i-carbon-add" aria-hidden="true" />
          {{ filterType === 'js' ? t('pages.snippetsPage.addJs') : filterType === 'css' ? t('pages.snippetsPage.addCss') : t('pages.snippetsPage.addSnippet') }}
        </button>
      </div>
    </div>

    <!-- Editor modal -->
    <BaseModal
      v-if="editing"
      :title="t('pages.snippetsPage.editModal.title')"
      width="640px"
      max-height="85vh"
      @close="cancelEditor"
    >
      <div class="px-5 pt-4 pb-2 flex items-center gap-3">
        <input
          v-model="editName"
          type="text"
          :placeholder="t('pages.snippetsPage.editModal.namePlaceholder')"
          class="flex-1 border border-admin-border rounded px-2.5 py-1.5 text-sm font-semibold focus:outline-none focus:border-admin-accent"
        >
        <select
          v-model="editType"
          class="px-2 py-1.5 text-xs font-semibold border border-admin-border rounded bg-admin-surface cursor-pointer"
        >
          <option value="css">CSS</option>
          <option v-if="allowCustomJs" value="js">JS</option>
        </select>
      </div>
      <div v-if="editType === 'js'" class="px-5 pb-3 flex items-center gap-3">
        <label for="snippet-placement" class="text-xs font-semibold">{{ placementText('runOn') }}</label>
        <select id="snippet-placement" v-model="editPlacement" class="border border-admin-border rounded px-2 py-1.5 text-sm bg-admin-surface">
          <option value="site">{{ placementText('siteWide') }}</option>
          <option value="pages">{{ placementText('selectedPages') }}</option>
        </select>
      </div>
      <div class="px-5 pb-4">
        <textarea
          v-model="editCode"
          :placeholder="editType === 'css' ? ':root { --accent: #e63946; }' : '// Your custom JavaScript here'"
          spellcheck="false"
          class="w-full min-h-[280px] border border-admin-border rounded px-3 py-2.5 font-mono text-[13px] leading-relaxed resize-y focus:outline-none focus:border-admin-accent bg-admin-rail-bg text-white"
        ></textarea>
      </div>

      <template #footer>
        <button class="btn-secondary" @click="cancelEditor">{{ t('pages.snippetsPage.editModal.cancel') }}</button>
        <button class="btn-primary" @click="saveEditor">{{ t('pages.snippetsPage.editModal.save') }}</button>
      </template>
    </BaseModal>
  </template>
</template>
