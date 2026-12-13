<script setup lang="ts">
import { computed, ref } from 'vue'
import { createEncodingPreset, getEncodingCatalog, submitEncodingJobs } from '@/api/client'
import type { EncodingBatchResponse, EncodingCatalog, EncodingPreset, EncodingRecipe } from '@/api/types'
import BaseModal from '@/components/ui/BaseModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import EncodingRecipeFields from './EncodingRecipeFields.vue'
import { cloneRecipe, compatibleFilenames } from '@/encoding/recipe'
import { toErrorMessage } from '@/utils/error'

const props = defineProps<{ filenames: string[] }>()
// Keep the opened selection stable while queue results and retries remain in
// the modal; the parent is free to update its live selection after enqueue.
const filenames = ref([...props.filenames])
const emit = defineEmits<{
  close: []
  queued: [EncodingBatchResponse['results']]
  catalogChanged: []
}>()

const catalog = ref<EncodingCatalog | null>(null)
const selectedSource = ref('')
const recipe = ref<EncodingRecipe | null>(null)
const presetRef = ref<{ id: number; revision: number } | null>(null)
const loading = ref(true)
const submitting = ref(false)
const saving = ref(false)
const error = ref('')
const results = ref<EncodingBatchResponse['results']>([])
const showSavePreset = ref(false)
const presetName = ref('')
const savedName = ref('')

const sourceOptions = computed(() => {
  if (!catalog.value) return []
  return [
    ...catalog.value.templates.map(template => ({ name: template.name, slug: `template:${template.id}` })),
    ...catalog.value.presets.map(preset => ({ name: preset.name, slug: `preset:${preset.id}` })),
  ]
})

const compatibility = computed(() => {
  if (!catalog.value || !recipe.value) return { compatible: [], incompatible: filenames.value }
  return compatibleFilenames(filenames.value, recipe.value.kind, catalog.value)
})

const overLimit = computed(() =>
  !!catalog.value && filenames.value.length > catalog.value.limits.batch_max_files,
)
const canSubmit = computed(() =>
  !!recipe.value
  && compatibility.value.incompatible.length === 0
  && filenames.value.length > 0
  && !overLimit.value
  && !submitting.value
  && !saving.value,
)
const failedResults = computed(() => results.value.filter(result => result.error || result.job_id == null))

function selectSource(value: string) {
  if (!catalog.value) return
  selectedSource.value = value
  if (value.startsWith('preset:')) {
    const preset = catalog.value.presets.find(item => item.id === Number(value.slice(7)))
    if (!preset) return
    recipe.value = cloneRecipe(preset.recipe)
    presetRef.value = { id: preset.id, revision: preset.revision }
  } else {
    const template = catalog.value.templates.find(item => item.id === value.slice(9))
    if (!template) return
    recipe.value = cloneRecipe(template.recipe)
    presetRef.value = null
  }
  results.value = []
  savedName.value = ''
}

async function loadCatalog() {
  loading.value = true
  try {
    catalog.value = await getEncodingCatalog()
    const firstCompatible = sourceOptions.value.find(option => {
      const value = String(option.slug)
      const candidate = value.startsWith('preset:')
        ? catalog.value!.presets.find(item => item.id === Number(value.slice(7)))?.recipe
        : catalog.value!.templates.find(item => item.id === value.slice(9))?.recipe
      return candidate
        && compatibleFilenames(filenames.value, candidate.kind, catalog.value!).incompatible.length === 0
    })
    const first = firstCompatible ?? sourceOptions.value[0]
    if (first) selectSource(String(first.slug))
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not load encoding presets. Reload the page to try again.')
  } finally {
    loading.value = false
  }
}

async function submit(toSubmit = filenames.value) {
  if (!recipe.value || submitting.value || saving.value) return
  submitting.value = true
  error.value = ''
  try {
    const response = await submitEncodingJobs({
      filenames: toSubmit,
      recipe: cloneRecipe(recipe.value),
      preset: presetRef.value,
    })
    if (toSubmit.length === filenames.value.length) {
      results.value = response.results
    } else {
      const retried = new Map(response.results.map(result => [result.filename, result]))
      results.value = results.value.map(result => retried.get(result.filename) ?? result)
    }
    emit('queued', response.results)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not queue encoding jobs. Try again.')
  } finally {
    submitting.value = false
  }
}

async function retryFailed() {
  await submit(failedResults.value.map(result => result.filename))
}

async function savePreset() {
  if (!recipe.value || !presetName.value.trim() || saving.value || submitting.value) return
  saving.value = true
  error.value = ''
  try {
    const saved: EncodingPreset = await createEncodingPreset({
      name: presetName.value.trim(),
      recipe: cloneRecipe(recipe.value),
    })
    catalog.value?.presets.push(saved)
    selectedSource.value = `preset:${saved.id}`
    presetRef.value = { id: saved.id, revision: saved.revision }
    savedName.value = saved.name
    showSavePreset.value = false
    presetName.value = ''
    emit('catalogChanged')
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not save preset. Try again.')
  } finally {
    saving.value = false
  }
}

void loadCatalog()
</script>

<template>
  <BaseModal title="Encode media" width="min(720px, calc(100vw - 2rem))" max-height="min(780px, calc(100vh - 2rem))" @close="emit('close')">
    <LoadingPlaceholder v-if="loading" text="Loading encoding options..." />
    <div v-else class="overflow-y-auto px-5 py-4 space-y-5">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <div v-if="catalog && recipe" class="grid gap-5 md:grid-cols-[minmax(0,1fr)_minmax(0,1.25fr)]">
        <div class="space-y-4">
          <div>
            <label class="block text-xs text-admin-muted mb-1">Preset or template</label>
            <SearchSelect
              aria-label="Preset or template"
              :model-value="selectedSource"
              :options="sourceOptions"
              :clearable="false"
              :searchable="sourceOptions.length > 6"
              :disabled="saving || submitting"
              @update:model-value="selectSource(String($event))"
            />
          </div>

          <div class="rounded-lg border border-admin-border bg-admin-bg p-3">
            <div class="text-xs font-semibold text-admin-fg mb-2">{{ filenames.length }} selected file{{ filenames.length === 1 ? '' : 's' }}</div>
            <ul class="max-h-32 overflow-y-auto space-y-1">
              <li v-for="filename in filenames" :key="filename" class="text-[11px] font-mono break-all" :class="compatibility.incompatible.includes(filename) ? 'text-admin-danger-text' : 'text-admin-muted'">
                {{ filename }}
              </li>
            </ul>
          </div>

          <div v-if="compatibility.incompatible.length" class="text-xs text-admin-danger-text">
            This recipe cannot encode {{ compatibility.incompatible.length }} selected file{{ compatibility.incompatible.length === 1 ? '' : 's' }}. Choose a compatible recipe or change the selection.
          </div>
          <div v-if="overLimit" class="text-xs text-admin-danger-text">
            Select at most {{ catalog.limits.batch_max_files }} files per batch.
          </div>
        </div>

        <div class="space-y-4">
          <EncodingRecipeFields v-model="recipe" :limits="catalog.limits" :disabled="submitting || saving" />

          <div class="border-t border-admin-border pt-4">
            <button v-if="!showSavePreset" data-testid="show-save-preset" class="text-xs text-admin-accent hover:underline disabled:opacity-50" :disabled="submitting" @click="showSavePreset = true">
              Save draft as preset
            </button>
            <div v-else class="flex flex-col sm:flex-row gap-2">
              <input v-model="presetName" data-testid="preset-name" class="input-base flex-1" placeholder="Preset name" aria-label="Preset name" :disabled="saving || submitting" @keydown.enter.prevent="savePreset">
              <button data-testid="save-preset" class="btn-secondary text-xs" :disabled="saving || submitting || !presetName.trim()" @click="savePreset">
                {{ saving ? 'Saving...' : 'Save preset' }}
              </button>
              <button class="text-xs text-admin-muted" :disabled="saving || submitting" @click="showSavePreset = false">Cancel</button>
            </div>
            <p v-if="savedName" class="text-xs text-admin-success-text mt-2">Saved as {{ savedName }}. Instance defaults were not changed.</p>
          </div>
        </div>
      </div>

      <div v-if="results.length" class="border-t border-admin-border pt-4 space-y-2">
        <div class="text-xs font-semibold text-admin-fg">Queue results</div>
        <div v-for="result in results" :key="result.filename" class="flex items-start justify-between gap-3 rounded-md bg-admin-bg px-3 py-2 text-xs">
          <span class="font-mono break-all">{{ result.filename }}</span>
          <RouterLink v-if="result.job_id != null" :to="{ path: '/admin/baitai', query: { media: result.filename } }" class="shrink-0 text-admin-accent">Job {{ result.job_id }}</RouterLink>
          <span v-else class="shrink-0 text-admin-danger-text">{{ result.error || 'Not queued' }}</span>
        </div>
        <button v-if="failedResults.length" data-testid="retry-failed-encodes" class="btn-secondary text-xs" :disabled="submitting" @click="retryFailed">
          Retry {{ failedResults.length }} failed
        </button>
      </div>
    </div>

    <template #footer>
      <button class="btn-secondary" @click="emit('close')">Close</button>
      <button v-if="!results.length" data-testid="queue-encoding" class="btn-primary" :disabled="!canSubmit" @click="submit()">
        {{ submitting ? 'Queueing...' : `Queue ${filenames.length} encode${filenames.length === 1 ? '' : 's'}` }}
      </button>
    </template>
  </BaseModal>
</template>
