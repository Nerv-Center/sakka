<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { getSettings, updateSettings } from '../../api/client'
import { useSaveState } from '../../composables/useSaveState'
import { useFormSnapshot } from '../../composables/useFormSnapshot'
import ErrorBanner from '../../components/ui/ErrorBanner.vue'
import SectionCard from '../../components/ui/SectionCard.vue'
import FormField from '../../components/ui/FormField.vue'

const wasmPreview = ref(true)
const tinymistLsp = ref(true)
const tinymistPath = ref('')

const loading = ref(true)
const { saving, saveStatus, error, save } = useSaveState()
const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  wasmPreview.value,
  tinymistLsp.value,
  tinymistPath.value,
])

onMounted(async () => {
  try {
    const settings = await getSettings()
    wasmPreview.value = settings.config.editor?.wasm_preview ?? true
    tinymistLsp.value = settings.config.editor?.tinymist_lsp ?? true
    tinymistPath.value = settings.config.editor?.tinymist_path ?? ''
    takeSnapshot()
  } catch (e: any) {
    error.value = e.message || 'Failed to load settings'
  } finally {
    loading.value = false
  }
})

function saveSettings() {
  save(async () => {
    await updateSettings({
      editor_wasm_preview: wasmPreview.value,
      editor_tinymist_lsp: tinymistLsp.value,
      editor_tinymist_path: tinymistPath.value || undefined,
    })
    takeSnapshot()
  })
}
</script>

<template>
  <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">Loading settings...</div>

  <template v-else>
    <div class="max-w-xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <SectionCard title="Editor Features">
        <div class="space-y-4">
          <label class="flex items-center gap-3 cursor-pointer">
            <input
              v-model="wasmPreview"
              type="checkbox"
              class="w-4 h-4 rounded border-gray-300 text-indigo-500 focus:ring-indigo-400"
            >
            <div>
              <span class="text-sm text-gray-900">WASM Preview</span>
              <p class="text-xs text-gray-400 mt-0.5">
                Compile Typst in the browser for instant visual preview (~5 MB download on first use,
                cached permanently after that)
              </p>
            </div>
          </label>

          <label class="flex items-center gap-3 cursor-pointer">
            <input
              v-model="tinymistLsp"
              type="checkbox"
              class="w-4 h-4 rounded border-gray-300 text-indigo-500 focus:ring-indigo-400"
            >
            <div>
              <span class="text-sm text-gray-900">Tinymist LSP</span>
              <p class="text-xs text-gray-400 mt-0.5">
                Real-time error diagnostics and smart autocomplete powered by the Tinymist language
                server. Requires the <code class="font-mono">tinymist</code> binary in PATH.
              </p>
            </div>
          </label>

          <FormField
            label="Tinymist path"
            hint="Override auto-detection — leave empty to use the binary found in PATH"
          >
            <input
              v-model="tinymistPath"
              type="text"
              placeholder="/usr/local/bin/tinymist"
              class="input-base font-mono"
              :disabled="!tinymistLsp"
            >
          </FormField>
        </div>
      </SectionCard>

      <div class="mt-4 flex items-center gap-3">
        <button class="btn-primary" :disabled="loading || !isDirty || saving" @click="saveSettings">
          {{ saving ? 'Saving...' : 'Save' }}
        </button>
        <span v-if="saveStatus === 'saved'" class="text-sm text-emerald-600">Saved</span>
      </div>
    </div>
  </template>
</template>
