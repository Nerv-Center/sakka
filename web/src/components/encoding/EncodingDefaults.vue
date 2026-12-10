<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { getEncodingCatalog, updateEncodingDefault } from '@/api/client'
import type { EncodingCatalog } from '@/api/types'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()

type DefaultKind = 'avif' | 'jxl' | 'video'

const emit = defineEmits<{ defaultsChanged: [Record<string, number>] }>()
const catalog = ref<EncodingCatalog | null>(null)
const savingKind = ref<DefaultKind | null>(null)
const error = ref('')

const kinds: DefaultKind[] = ['avif', 'jxl', 'video']

function optionsFor(kind: DefaultKind) {
  return [
    { name: t(kind === 'video' ? 'components.encodingDefaults.videoUnset' : 'components.encodingDefaults.imageUnset'), slug: '' },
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
  <SectionCard :title="t('components.encodingDefaults.title')">
    <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
    <div v-if="catalog" class="divide-y divide-admin-border">
      <div v-for="kind in kinds" :key="kind" class="grid gap-2 py-3 sm:grid-cols-[minmax(0,1fr)_minmax(220px,0.8fr)] sm:items-center">
        <div class="text-sm text-admin-fg">{{ t(`components.encodingDefaults.${kind}`) }}</div>
        <SearchSelect
          :aria-label="t('components.encodingDefaults.presetLabel', { label: t(`components.encodingDefaults.${kind}`) })"
          :data-kind="kind"
          :model-value="valueFor(kind)"
          :options="optionsFor(kind)"
          :clearable="false"
          :searchable="optionsFor(kind).length > 6"
          :disabled="savingKind !== null"
          @update:model-value="setDefault(kind, String($event))"
        />
      </div>
    </div>
  </SectionCard>
</template>
