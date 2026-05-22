<script setup lang="ts">
import { computed } from 'vue'
import { useRouter } from 'vue-router'
import { useAuth } from '@/composables/useAuth'
import { useBundle } from '@/composables/useBundle'
import { bundles, bundleLandingPath } from '@/bundles'

const router = useRouter()
const { isAdmin } = useAuth()
const { activeBundleId } = useBundle()

// With exactly two bundles (admin, editor), the "other" bundle is the one
// not currently active. If a third bundle ever lands, this collapses to
// the first non-active entry and a follow-up should reintroduce a picker.
const otherBundle = computed(() =>
  Object.values(bundles).find(b => b.id !== activeBundleId.value),
)

// Icon represents the destination bundle, not the action.
const otherIcon = computed(() =>
  otherBundle.value?.id === 'editor' ? 'i-carbon-pen' : 'i-carbon-dashboard',
)

function switchTo() {
  if (!otherBundle.value) return
  router.push(bundleLandingPath(otherBundle.value.id))
}
</script>

<template>
  <button
    v-if="isAdmin && otherBundle"
    class="w-full flex items-center gap-2.5 px-2.5 py-2 rounded-md text-sm text-[#a0a3b1] bg-transparent border-none cursor-pointer hover:bg-white/8 hover:text-gray-300 transition-colors"
    :aria-label="`Switch to ${otherBundle.label}`"
    @click="switchTo"
  >
    <div :class="otherIcon" class="text-lg op-70"></div>
    <span class="flex-1 text-left">{{ otherBundle.label }}</span>
    <div class="i-carbon-arrow-right text-xs op-40"></div>
  </button>
</template>
