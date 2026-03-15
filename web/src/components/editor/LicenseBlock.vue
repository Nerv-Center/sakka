<script setup lang="ts">
import { computed } from 'vue'
import { useEditorState } from '@/composables/useEditorState'
import { licenseName } from '@/data/licenses'
import LicensePicker from '@/components/ui/LicensePicker.vue'

defineProps<{ zone: 'header' | 'panel' }>()

const { license } = useEditorState()

const selectedLabel = computed(() => {
  if (!license.value) return 'Site default'
  return licenseName(license.value) ?? license.value
})

function handleUpdate(val: string) {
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
    <div class="p-3">
      <label class="text-xs font-medium text-gray-500 mb-1.5 block">License</label>
      <LicensePicker
        :model-value="license ?? ''"
        size="medium"
        placeholder="Site default"
        @update:model-value="handleUpdate"
      />
    </div>
  </template>
</template>
