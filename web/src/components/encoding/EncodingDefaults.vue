<script setup lang="ts">
import { computed, ref } from 'vue'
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

const kinds: { kind: DefaultKind; label: string; hint: string }[] = [
  { kind: 'avif', label: 'Automatic AVIF', hint: 'Used when AVIF conversion is enabled for uploads.' },
  { kind: 'jxl', label: 'Automatic JPEG XL', hint: 'Used when JPEG XL conversion is enabled for uploads.' },
  { kind: 'video', label: 'Automatic video', hint: 'Used for future uploaded video jobs.' },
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
    error.value = toErrorMessage(e, 'Failed to update automatic encoding default')
  } finally {
    savingKind.value = null
  }
}

const hasPreset = computed(() => (catalog.value?.presets.length ?? 0) > 0)

async function load() {
  try {
    catalog.value = await getEncodingCatalog()
    emit('defaultsChanged', { ...catalog.value.defaults })
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to load automatic encoding defaults')
  }
}

void load()
</script>

<template>
  <SectionCard title="Automatic encoding defaults" description="Choose a saved preset for future uploads, or keep using the custom settings below.">
    <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
    <div v-if="catalog" class="divide-y divide-admin-border">
      <div v-for="item in kinds" :key="item.kind" class="grid gap-2 py-3 sm:grid-cols-[minmax(0,1fr)_minmax(220px,0.8fr)] sm:items-center">
        <div>
          <div class="text-sm text-admin-fg">{{ item.label }}</div>
          <p class="text-xs text-admin-muted mt-0.5">{{ item.hint }}</p>
        </div>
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
    <p v-if="catalog && !hasPreset" class="text-xs text-admin-muted pt-2">
      Create presets in <RouterLink :to="{ path: '/admin/baitai', query: { tab: 'presets' } }" class="text-admin-accent hover:underline">Manage → Encoding</RouterLink> to use them as automatic defaults.
    </p>
  </SectionCard>
</template>
