<script setup lang="ts">
import { computed } from 'vue'
import { useEditorState } from '@/composables/useEditorState'
import { LICENSE_OPTIONS, licenseName } from '@/data/licenses'
import SearchSelect from '@/components/SearchSelect.vue'

defineProps<{ zone: 'header' | 'panel' }>()

const { license } = useEditorState()

// Editor uses "Site default" for empty instead of "None"
const EDITOR_LICENSE_OPTIONS = [
  { name: 'Site default', slug: '', desc: 'Uses the license set in site settings' },
  ...LICENSE_OPTIONS.filter(o => o.slug !== ''),
]

const selectedLabel = computed(() => {
  if (!license.value) return 'Site default'
  return licenseName(license.value) ?? license.value
})

const selectedDescription = computed(() => {
  if (!license.value) return EDITOR_LICENSE_OPTIONS[0].desc
  const opt = EDITOR_LICENSE_OPTIONS.find(o => o.slug === license.value)
  return opt?.desc ?? 'Custom license'
})

const isCustom = computed(() => {
  if (!license.value) return false
  return !EDITOR_LICENSE_OPTIONS.some(o => o.slug === license.value)
})

function handleSelect(val: string) {
  license.value = val || null
}
</script>

<template>
  <!-- Header mode: compact inline -->
  <template v-if="zone === 'header'">
    <div class="flex items-center gap-2">
      <div class="i-carbon-license text-sm text-gray-400 shrink-0"></div>
      <span class="text-xs text-gray-500">{{ selectedLabel }}</span>
    </div>
  </template>

  <!-- Panel mode: full selection -->
  <template v-else>
    <div class="p-3 space-y-3">
      <div>
        <label class="text-xs font-medium text-gray-500 mb-1.5 block">License</label>
        <SearchSelect
          :model-value="license ?? ''"
          :options="EDITOR_LICENSE_OPTIONS"
          secondary-key="desc"
          placeholder="Site default"
          @update:model-value="handleSelect($event as string)"
        />
      </div>

      <p class="text-xs text-gray-400 leading-relaxed">
        {{ selectedDescription }}
      </p>

      <!-- Custom license input (shown when value doesn't match any preset) -->
      <div v-if="isCustom">
        <label class="text-xs font-medium text-gray-500 mb-1.5 block">Custom License</label>
        <input
          type="text"
          :value="license ?? ''"
          placeholder="e.g. MIT, Apache-2.0"
          class="w-full text-sm px-2.5 py-1.5 rounded-md border border-gray-200 bg-white text-gray-700 outline-none focus:border-indigo-300 placeholder:text-gray-300"
          @input="license = ($event.target as HTMLInputElement).value || null"
        />
      </div>

      <button
        v-if="license && !isCustom"
        class="text-xs text-indigo-500 hover:text-indigo-700 bg-transparent border-none cursor-pointer p-0"
        @click="license = 'custom'"
      >
        Use a custom license instead
      </button>
    </div>
  </template>
</template>
