<script setup lang="ts">
import { ref, provide } from 'vue'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()

defineProps<{
  activeCount?: number
}>()

provide('filter-sheet', true)

const open = ref(false)

function toggle() { open.value = !open.value }
function close() { open.value = false }

defineExpose({ close })
</script>

<template>
  <button
    class="select-trigger text-xs px-2 py-1 gap-1 h-7.5"
    @click="toggle"
  >
    <div class="i-carbon-filter text-xs" :class="activeCount ? 'text-admin-accent' : 'text-admin-muted'" />
    <span>{{ t('ui.filterSheet.filterButton') }}</span>
    <span
      v-if="activeCount"
      class="w-1.5 h-1.5 rounded-full bg-admin-accent"
    />
  </button>

  <Teleport to="body">
    <Transition name="fs">
      <div v-if="open" class="fixed inset-0 z-50">
        <div class="absolute inset-0 bg-black/30" @click="close" />

        <div class="absolute bottom-0 left-0 right-0 bg-admin-surface rounded-t-2xl max-h-[80vh] overflow-y-auto z-10 shadow-xl">
          <div class="flex justify-center pt-3 pb-1">
            <div class="w-8 h-1 rounded-full bg-admin-border" />
          </div>

          <div class="px-4 pb-3 flex items-center justify-between">
            <span class="text-sm font-semibold text-admin-fg">{{ t('ui.filterSheet.title') }}</span>
            <button
              class="text-xs font-medium text-admin-accent bg-transparent border-none cursor-pointer"
              @click="close"
            >{{ t('ui.filterSheet.done') }}</button>
          </div>

          <div class="px-4 pb-6 flex flex-col gap-4">
            <slot />
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.fs-enter-active { transition: opacity 0.2s ease-out; }
.fs-enter-active > :last-child { transition: transform 0.25s ease-out; }
.fs-leave-active { transition: opacity 0.15s ease-in; }
.fs-leave-active > :last-child { transition: transform 0.2s ease-in; }
.fs-enter-from { opacity: 0; }
.fs-enter-from > :last-child { transform: translateY(100%); }
.fs-leave-to { opacity: 0; }
.fs-leave-to > :last-child { transform: translateY(100%); }

</style>
