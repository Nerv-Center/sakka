<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted } from 'vue'
import { useRouter } from 'vue-router'
import { useAuth } from '@/composables/useAuth'
import { useBundle } from '@/composables/useBundle'
import { bundles, bundleLandingPath } from '@/bundles'

const router = useRouter()
const { user } = useAuth()
const { activeBundleId, activeBundle } = useBundle()

// Admins can switch bundles; everyone else is locked.
const canSwitch = computed(() => user.value?.role === 'admin')

const open = ref(false)

function toggle() {
  if (canSwitch.value) open.value = !open.value
}

function close() {
  open.value = false
}

const otherBundles = computed(() =>
  Object.values(bundles).filter(b => b.id !== activeBundleId.value),
)

function switchTo(bundleId: string) {
  close()
  router.push(bundleLandingPath(bundleId))
}

// Close on outside click
function onDocClick(e: MouseEvent) {
  if (!(e.target as HTMLElement).closest('.bundle-switcher')) close()
}

onMounted(() => document.addEventListener('click', onDocClick))
onUnmounted(() => document.removeEventListener('click', onDocClick))
</script>

<template>
  <div class="bundle-switcher relative">
    <button
      class="w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-md text-sm bg-white/5 text-white/80 border-none cursor-pointer transition-colors"
      :class="canSwitch ? 'hover:bg-white/10' : 'cursor-default'"
      :disabled="!canSwitch"
      @click="toggle"
    >
      <span class="flex items-center gap-2">
        <span class="w-1.5 h-1.5 rounded-full bg-indigo-400"></span>
        {{ activeBundle?.label ?? 'Admin' }}
      </span>
      <div v-if="canSwitch" class="i-carbon-chevron-down text-xs op-60" />
    </button>

    <!-- Dropdown -->
    <div
      v-if="open"
      class="absolute left-0 right-0 mt-1 z-10 bg-[#252543] rounded-md shadow-lg border border-white/10 overflow-hidden"
    >
      <button
        v-for="b in otherBundles"
        :key="b.id"
        class="w-full text-left px-3 py-2 text-sm text-white/80 bg-transparent border-none cursor-pointer hover:bg-white/10 transition-colors flex items-center gap-2"
        @click="switchTo(b.id)"
      >
        <span class="w-1.5 h-1.5 rounded-full bg-white/30"></span>
        {{ b.label }}
      </button>
    </div>
  </div>
</template>
