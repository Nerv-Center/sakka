<script setup lang="ts">
import { computed, ref } from 'vue'
import {
  createEncodingPreset,
  deleteEncodingPreset,
  getEncodingCatalog,
  updateEncodingPreset,
} from '@/api/client'
import type { EncodingCatalog, EncodingPreset, EncodingRecipe } from '@/api/types'
import BaseModal from '@/components/ui/BaseModal.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import EncodingRecipeFields from './EncodingRecipeFields.vue'
import { cloneRecipe } from '@/encoding/recipe'
import { toErrorMessage } from '@/utils/error'

const catalog = ref<EncodingCatalog | null>(null)
const loading = ref(true)
const saving = ref(false)
const error = ref('')
const editing = ref<EncodingPreset | null>(null)
const creating = ref(false)
const draftName = ref('')
const draftRecipe = ref<EncodingRecipe | null>(null)
const selectedTemplate = ref('')
const deleteTarget = ref<EncodingPreset | null>(null)

const templateOptions = computed(() =>
  (catalog.value?.templates ?? []).map(template => ({ name: template.name, slug: template.id })),
)

function isDefault(preset: EncodingPreset): boolean {
  return Object.values(catalog.value?.defaults ?? {}).includes(preset.id)
}

function openCreate() {
  const template = catalog.value?.templates[0]
  if (!template) return
  creating.value = true
  editing.value = null
  draftName.value = ''
  selectedTemplate.value = template.id
  draftRecipe.value = cloneRecipe(template.recipe)
}

function openEdit(preset: EncodingPreset) {
  creating.value = false
  editing.value = preset
  draftName.value = preset.name
  selectedTemplate.value = catalog.value?.templates.find(template => template.recipe.kind === preset.recipe.kind)?.id ?? ''
  draftRecipe.value = cloneRecipe(preset.recipe)
}

function closeEditor() {
  creating.value = false
  editing.value = null
  draftRecipe.value = null
  error.value = ''
}

function selectTemplate(id: string) {
  if (!creating.value) return
  const template = catalog.value?.templates.find(item => item.id === id)
  if (!template) return
  selectedTemplate.value = id
  draftRecipe.value = cloneRecipe(template.recipe)
}

async function savePreset() {
  if (!draftRecipe.value || !draftName.value.trim() || saving.value) return
  saving.value = true
  error.value = ''
  try {
    if (editing.value) {
      const saved = await updateEncodingPreset(editing.value.id, {
        name: draftName.value.trim(),
        recipe: cloneRecipe(draftRecipe.value),
        revision: editing.value.revision,
      })
      const index = catalog.value?.presets.findIndex(item => item.id === saved.id) ?? -1
      if (catalog.value && index >= 0) catalog.value.presets[index] = saved
    } else {
      const saved = await createEncodingPreset({ name: draftName.value.trim(), recipe: cloneRecipe(draftRecipe.value) })
      catalog.value?.presets.push(saved)
    }
    closeEditor()
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to save preset')
  } finally {
    saving.value = false
  }
}

async function executeDelete() {
  if (!deleteTarget.value) return
  const target = deleteTarget.value
  saving.value = true
  error.value = ''
  try {
    await deleteEncodingPreset(target.id)
    if (catalog.value) catalog.value.presets = catalog.value.presets.filter(item => item.id !== target.id)
    deleteTarget.value = null
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to delete preset')
  } finally {
    saving.value = false
  }
}

async function load() {
  loading.value = true
  try {
    catalog.value = await getEncodingCatalog()
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to load encoding presets')
  } finally {
    loading.value = false
  }
}

void load()
</script>

<template>
  <div class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div class="min-w-0 flex-1">
        <h2 class="text-sm font-semibold text-admin-fg">Encoding presets</h2>
        <p class="text-xs text-admin-muted mt-0.5">Reusable recipes for manual and automatic encoding.</p>
      </div>
      <button class="btn-primary text-sm shrink-0" :disabled="!catalog?.templates.length" @click="openCreate">New preset</button>
    </div>

    <ErrorBanner v-if="error && !editing && !creating" :message="error" @dismiss="error = ''" />
    <LoadingPlaceholder v-if="loading" text="Loading presets..." />
    <EmptyState v-else-if="catalog && catalog.presets.length === 0" icon="i-carbon-settings-adjust">
      <h3 class="text-base font-semibold text-admin-fg">No saved presets</h3>
      <p class="max-w-sm leading-relaxed">Create a preset from one of the built-in encoding templates.</p>
    </EmptyState>
    <div v-else-if="catalog" class="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
      <div v-for="preset in catalog.presets" :key="preset.id" class="rounded-lg border border-admin-border bg-admin-surface p-4">
        <div class="flex items-start justify-between gap-3">
          <div class="min-w-0">
            <div class="font-semibold text-sm text-admin-fg truncate">{{ preset.name }}</div>
            <div class="text-[11px] uppercase tracking-wide text-admin-muted mt-1">{{ preset.recipe.kind }} · revision {{ preset.revision }}</div>
          </div>
          <span v-if="isDefault(preset)" class="text-[10px] rounded bg-admin-accent-soft px-2 py-0.5 text-admin-accent">Default</span>
        </div>
        <div class="flex gap-2 mt-4">
          <button :data-testid="`edit-preset-${preset.id}`" class="btn-secondary text-xs" @click="openEdit(preset)">Edit</button>
          <button v-if="!isDefault(preset)" :data-testid="`delete-preset-${preset.id}`" class="btn-danger text-xs" @click="deleteTarget = preset">Delete</button>
        </div>
      </div>
    </div>

    <BaseModal v-if="(creating || editing) && catalog && draftRecipe" :title="editing ? 'Edit preset' : 'New preset'" width="min(620px, calc(100vw - 2rem))" max-height="min(760px, calc(100vh - 2rem))" @close="closeEditor">
      <div class="px-5 py-4 overflow-y-auto space-y-4">
        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
        <div>
          <label class="block text-xs text-admin-muted mb-1">Name</label>
          <input v-model="draftName" data-testid="preset-name" class="input-base w-full" aria-label="Preset name" :disabled="saving" autofocus>
        </div>
        <div>
          <label class="block text-xs text-admin-muted mb-1">Format</label>
          <SearchSelect
            aria-label="Preset template"
            data-testid="preset-kind"
            :model-value="selectedTemplate"
            :options="templateOptions"
            :clearable="false"
            :searchable="false"
            :disabled="!!editing || saving"
            @update:model-value="selectTemplate(String($event))"
          />
          <p v-if="editing" class="text-[11px] text-admin-muted mt-1">Create a new preset to change format.</p>
          <p v-if="editing && isDefault(editing)" class="text-[11px] text-admin-muted mt-1">
            Changes apply to future uploads. Queued jobs keep their existing options.
          </p>
        </div>
        <EncodingRecipeFields v-model="draftRecipe" :limits="catalog.limits" :disabled="saving" />
      </div>
      <template #footer>
        <button class="btn-secondary" :disabled="saving" @click="closeEditor">Cancel</button>
        <button data-testid="save-preset" class="btn-primary" :disabled="saving || !draftName.trim()" @click="savePreset">{{ saving ? 'Saving...' : 'Save preset' }}</button>
      </template>
    </BaseModal>

    <ConfirmModal
      v-if="deleteTarget"
      title="Delete encoding preset"
      :message="`Delete ${deleteTarget.name}? This cannot be undone.`"
      confirm-label="Delete"
      :loading="saving"
      variant="danger"
      @confirm="executeDelete"
      @cancel="deleteTarget = null"
    />
  </div>
</template>
