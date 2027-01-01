<script setup lang="ts">
import { ref, computed, onBeforeUnmount, shallowRef, nextTick, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { EditorState } from '@codemirror/state'
import { EditorView, keymap, lineNumbers } from '@codemirror/view'
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands'
import { oneDark } from '@codemirror/theme-one-dark'
import { typstLanguage } from '@/editor/typstHighlight'
import { typstAutocomplete } from '@/editor/typstAutocomplete'
import { reportUnsavedWork } from '@/utils/unsaved-work'
import { getLibModule, updateLibModule } from '@/api/client'
import { useSaveState } from '@/composables/useSaveState'
import { usePageLoad } from '@/composables/usePageLoad'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const moduleName = route.params.name as string

const content = ref('')
const originalContent = ref('')
const exports = ref<string[]>([])
const { saving, saveStatus, error, save: doSave } = useSaveState()

const editorRef = ref<HTMLDivElement | null>(null)
const editorView = shallowRef<EditorView | null>(null)

const isDirty = computed(() => content.value !== originalContent.value)
reportUnsavedWork(() => isDirty.value)

function parseExportsClient(source: string): string[] {
  return source.split('\n')
    .filter(line => line.startsWith('#let '))
    .map(line => {
      const rest = line.slice(5)
      const match = rest.match(/^[\w-]+/)
      return match ? match[0] : ''
    })
    .filter(Boolean)
}

const { loading } = usePageLoad(async () => {
  const mod = await getLibModule(moduleName)
  content.value = mod.content
  originalContent.value = mod.content
  exports.value = mod.exports
}, error)

// Initialize editor once loading finishes
watch(loading, (val) => {
  if (!val) nextTick(() => initEditor())
}, { flush: 'post' })

function initEditor() {
  if (!editorRef.value) return

  const state = EditorState.create({
    doc: content.value,
    extensions: [
      lineNumbers(),
      history(),
      keymap.of([
        ...defaultKeymap,
        ...historyKeymap,
        { key: 'Mod-s', run: () => { handleSave(); return true } },
      ]),
      typstLanguage(),
      typstAutocomplete(),
      oneDark,
      EditorView.updateListener.of((update) => {
        if (update.docChanged) {
          content.value = update.state.doc.toString()
          exports.value = parseExportsClient(content.value)
        }
      }),
      EditorView.theme({
        '&': { height: '100%' },
        '.cm-scroller': { overflow: 'auto' },
      }),
    ],
  })

  editorView.value = new EditorView({
    state,
    parent: editorRef.value,
  })
}

function handleSave() {
  doSave(async () => {
    await updateLibModule(moduleName, content.value)
    originalContent.value = content.value
  })
}

onBeforeUnmount(() => {
  editorView.value?.destroy()
})
</script>

<template>
  <div class="flex flex-col h-full">
    <!-- Toolbar -->
    <div class="h-12 border-b border-admin-border flex items-center gap-3 px-4 shrink-0">
      <button
        class="text-xs text-admin-muted hover:text-admin-fg flex items-center gap-1 bg-transparent border-none cursor-pointer"
        @click="router.push('/library')"
      >
        <div class="i-carbon-arrow-left text-sm"></div>
        {{ t('pages.libraryEditorPage.backToLibrary') }}
      </button>

      <div class="w-px h-5 bg-admin-border"></div>

      <span class="text-sm font-medium text-admin-fg">{{ moduleName }}.typ</span>

      <span v-if="isDirty" class="text-[10px] text-admin-warning-text font-medium">{{ t('pages.libraryEditorPage.unsaved') }}</span>
      <span v-else-if="saveStatus === 'saved'" class="text-[10px] text-admin-success-text">{{ t('pages.libraryEditorPage.saved') }}</span>

      <div class="flex-1"></div>

      <!-- Detected exports -->
      <div v-if="exports.length > 0" class="hidden sm:flex items-center gap-1.5 mr-2">
        <span class="text-[10px] text-admin-muted">{{ t('pages.libraryEditorPage.exportsLabel') }}</span>
        <span
          v-for="exp in exports"
          :key="exp"
          class="text-[10px] px-1.5 py-0.5 bg-admin-surface text-admin-muted rounded"
        >{{ exp }}</span>
      </div>

      <button
        class="btn-primary text-xs"
        :disabled="saving || !isDirty"
        @click="handleSave"
      >
        {{ saving ? t('pages.libraryEditorPage.saving') : t('pages.libraryEditorPage.save') }}
      </button>
    </div>

    <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

    <!-- Editor -->
    <div v-if="loading" class="flex-1 flex items-center justify-center text-sm text-admin-muted">
      {{ t('pages.libraryEditorPage.loading') }}
    </div>
    <div v-else ref="editorRef" class="flex-1 overflow-hidden"></div>
  </div>
</template>
