<script setup lang="ts">
import { ref } from 'vue'
import { getEncodingCatalog, updateEncodingDefault } from '@/api/client'
import type { EncodingCatalog } from '@/api/types'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import { toErrorMessage } from '@/utils/error'

type DefaultKind = 'avif' | 'jxl' | 'video'

const emit = defineEmits<{ defaultsChanged: [Record<string, number>] }>()
const catalog = ref<EncodingCatalog | null>(null)
const savingKind = ref<DefaultKind | null>(null)
const error = ref('')

const kinds: { kind: DefaultKind; label: string }[] = [
  { kind: 'avif', label: 'Automatic AVIF' },
  { kind: 'jxl', label: 'Automatic JPEG XL' },
  { kind: 'video', label: 'Automatic video' },
]

function optionsFor(kind: DefaultKind) {
  return [
    { name: 'Custom settings below', slug: '' },
    ...(catalog.value?.presets ?? [])
      .filter(preset => preset.recipe.kind === kind)
      .map(preset => ({ name: preset.name, slug: String(preset.id) })),
  ]
}

function valueFor(kind: DefaultKind): string {
  const value = catalog.value?.defaults[kind]
  return value == null ? '' : String(value)
}

async function setDefault(kind: DefaultKind, rawValue: string) {
  savingKind.value = kind
  error.value = ''
  try {
    catalog.value = await updateEncodingDefault({ kind, preset_id: rawValue ? Number(rawValue) : null })
    emit('defaultsChanged', { ...catalog.value.defaults })
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not update automatic encoding default. Try again.')
  } finally {
    savingKind.value = null
  }
}


async function load() {
  try {
    catalog.value = await getEncodingCatalog()
    emit('defaultsChanged', { ...catalog.value.defaults })
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not load automatic encoding defaults. Reload the page to try again.')
  }
}

void load()
</script>

<template>
  <SectionCard title="Automatic encoding defaults">
    <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
    <div v-if="catalog" class="divide-y divide-admin-border">
      <div v-for="item in kinds" :key="item.kind" class="grid gap-2 py-3 sm:grid-cols-[minmax(0,1fr)_minmax(220px,0.8fr)] sm:items-center">
        <div class="text-sm text-admin-fg">{{ item.label }}</div>
        <SearchSelect
          :aria-label="`${item.label} preset`"
          :data-kind="item.kind"
          :model-value="valueFor(item.kind)"
          :options="optionsFor(item.kind)"
          :clearable="false"
          :searchable="optionsFor(item.kind).length > 6"
          :disabled="savingKind !== null"
          @update:model-value="setDefault(item.kind, String($event))"
        />
      </div>
    </div>
  </SectionCard>
</template>
