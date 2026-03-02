<script setup lang="ts">
import type { BundleInfo } from '../../api/types'

defineProps<{
  bundle: BundleInfo
  installing?: boolean
}>()

defineEmits<{
  install: [bundle: BundleInfo]
}>()
</script>

<template>
  <div class="border border-gray-200 rounded-lg p-4 flex flex-col gap-2 bg-white" :data-bundle="bundle.slug">
    <div class="flex items-start justify-between gap-2">
      <div class="min-w-0">
        <h3 class="text-sm font-semibold text-gray-900 truncate">{{ bundle.name }}</h3>
        <span class="text-[10px] text-gray-400 font-mono">@preview/{{ bundle.package }}:{{ bundle.version }}</span>
      </div>
      <button
        v-if="!bundle.installed"
        class="btn-primary text-xs px-2.5 py-1 shrink-0"
        :disabled="installing"
        @click="$emit('install', bundle)"
      >
        {{ installing ? 'Installing...' : 'Install' }}
      </button>
      <span v-else class="text-xs text-green-600 font-medium shrink-0 flex items-center gap-1">
        <div class="i-carbon-checkmark text-[10px]"></div>
        Installed
      </span>
    </div>
    <p class="text-xs text-gray-500 leading-relaxed">{{ bundle.description }}</p>
  </div>
</template>
