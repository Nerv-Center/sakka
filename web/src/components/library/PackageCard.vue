<script setup lang="ts">
import type { PackageInfo } from '../../api/types'

defineProps<{
  pkg: PackageInfo
  installing?: boolean
}>()

defineEmits<{
  install: [pkg: PackageInfo]
}>()
</script>

<template>
  <div class="border border-gray-200 rounded-lg p-4 flex flex-col gap-2 bg-white">
    <div class="flex items-start justify-between gap-2">
      <div class="min-w-0">
        <h3 class="text-sm font-semibold text-gray-900 truncate">{{ pkg.name }}</h3>
        <div class="flex items-center gap-2 mt-0.5">
          <span class="text-[10px] text-gray-400 font-mono">v{{ pkg.version }}</span>
          <span v-if="pkg.license" class="text-[10px] text-gray-400">{{ pkg.license }}</span>
        </div>
      </div>
      <button
        v-if="!pkg.installed"
        class="btn-primary text-xs px-2.5 py-1 shrink-0"
        :disabled="installing"
        @click="$emit('install', pkg)"
      >
        {{ installing ? 'Installing...' : 'Install' }}
      </button>
      <span v-else class="text-xs text-green-600 font-medium shrink-0 flex items-center gap-1">
        <div class="i-carbon-checkmark text-[10px]"></div>
        Installed
      </span>
    </div>
    <p class="text-xs text-gray-500 leading-relaxed line-clamp-2">{{ pkg.description }}</p>
    <div v-if="(pkg.categories?.length ?? 0) > 0" class="flex flex-wrap gap-1 mt-auto">
      <span
        v-for="cat in pkg.categories"
        :key="cat"
        class="text-[10px] px-1.5 py-0.5 rounded-full bg-gray-100 text-gray-500"
      >{{ cat }}</span>
    </div>
    <a
      v-if="pkg.repository"
      :href="pkg.repository"
      target="_blank"
      rel="noopener"
      class="text-[10px] text-indigo-500 hover:text-indigo-700 mt-auto self-start"
    >Repository</a>
  </div>
</template>
