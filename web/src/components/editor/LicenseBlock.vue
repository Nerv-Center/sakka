<script setup lang="ts">
import { computed } from 'vue'
import { useEditorState } from '@/composables/useEditorState'
import { resolveLicense } from '@/editor/resolveLicense'
import LicensePicker from '@/components/ui/LicensePicker.vue'

defineProps<{ zone: 'header' | 'panel' }>()

const { license, selectedSpace, allSpaces, siteConfig } = useEditorState()

const resolved = computed(() => {
  const space = allSpaces.value.find(s => s.slug === selectedSpace.value)
  return resolveLicense(license.value, space, siteConfig.value)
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
      <span class="text-xs text-gray-500">
        {{ resolved.name }}<span v-if="resolved.fromDefault" class="italic text-gray-400"> (Site default)</span>
      </span>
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
      <p v-if="resolved.fromDefault" class="text-xs text-gray-400 mt-2">
        Currently using <strong>{{ resolved.name }}</strong> (inherited from site default). Pick a license above to override for this post.
      </p>
    </div>
  </template>
</template>
