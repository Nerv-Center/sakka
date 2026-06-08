<script setup lang="ts">
defineProps<{
  versionLabel: string
  canGoNewer: boolean
  canGoOlder: boolean
  restoring: boolean
  swapped: boolean
}>()

const emit = defineEmits<{
  'navigate': [delta: -1 | 1]
  'restore': []
  'swap': []
  'close': []
}>()
</script>

<template>
  <div class="flex-1 flex flex-col overflow-hidden">
    <!-- Diff banner -->
    <div class="px-4 py-2 bg-admin-rail-bg border-b border-white/10 flex items-center gap-2 shrink-0">
      <button
        class="text-admin-muted hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-white/10 transition-colors disabled:opacity-30 disabled:cursor-not-allowed"
        :disabled="!canGoNewer"
        @click="emit('navigate', -1)"
        title="Newer version"
      >
        <div class="i-carbon-chevron-up text-sm"></div>
      </button>
      <button
        class="text-admin-muted hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-white/10 transition-colors disabled:opacity-30 disabled:cursor-not-allowed"
        :disabled="!canGoOlder"
        @click="emit('navigate', 1)"
        title="Older version"
      >
        <div class="i-carbon-chevron-down text-sm"></div>
      </button>

      <div class="text-sm text-admin-muted truncate flex-1">
        <span class="text-white font-medium">{{ versionLabel }}</span>
      </div>

      <button
        class="px-2.5 py-1 text-xs rounded-md bg-amber-500 text-white hover:bg-amber-600 transition-colors disabled:opacity-50 cursor-pointer border-none flex items-center gap-1"
        :disabled="restoring"
        @click="emit('restore')"
      >
        <div v-if="restoring" class="i-carbon-renew text-sm animate-spin"></div>
        {{ restoring ? 'Loading...' : 'Load this version' }}
      </button>

      <button
        class="text-admin-muted hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-white/10 transition-colors"
        @click="emit('swap')"
        title="Swap sides"
      >
        <div class="i-carbon-arrows-horizontal text-sm"></div>
      </button>

      <button
        class="text-admin-muted hover:text-white bg-transparent border-none cursor-pointer p-1 rounded hover:bg-white/10 transition-colors"
        @click="emit('close')"
        title="Close diff (Esc)"
      >
        <div class="i-carbon-close text-sm"></div>
      </button>
    </div>

    <!-- Side labels -->
    <div class="flex shrink-0 border-b border-white/10">
      <div class="flex-1 px-3 py-1 text-[11px] text-admin-muted bg-admin-rail-bg border-r border-white/10">{{ swapped ? 'Current content' : 'Old version' }}</div>
      <div class="flex-1 px-3 py-1 text-[11px] text-admin-muted bg-admin-rail-bg">{{ swapped ? 'Old version' : 'Current content' }}</div>
    </div>

    <!-- MergeView container (slot) -->
    <slot />
  </div>
</template>
