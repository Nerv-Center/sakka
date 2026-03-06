<script setup lang="ts">
import { ref, computed } from 'vue'
import { useRouter } from 'vue-router'
import { listComponents } from '../api/client'
import type { ComponentInfo } from '../api/types'
import { usePageLoad } from '../composables/usePageLoad'
import ErrorBanner from '../components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '../components/ui/LoadingPlaceholder.vue'

const router = useRouter()
const search = ref('')
const components = ref<ComponentInfo[]>([])

const { loading, error } = usePageLoad(async () => {
  components.value = await listComponents()
})

const filtered = computed(() => {
  const q = search.value.toLowerCase()
  if (!q) return components.value
  return components.value.filter(
    c => c.name.includes(q) || c.label.toLowerCase().includes(q) || c.description.toLowerCase().includes(q)
  )
})
</script>

<template>
  <div class="flex flex-col h-full">
    <!-- Header -->
    <div class="px-8 py-5 bg-white border-b border-gray-200 shrink-0">
      <h1 class="text-xl font-semibold text-gray-900">Components</h1>
      <p class="text-sm text-gray-500 mt-1">Configure interactive components used in your content.</p>
    </div>

    <div class="flex-1 overflow-y-auto p-8">
      <ErrorBanner v-if="error" :message="error" />
      <LoadingPlaceholder v-if="loading" />

      <template v-else>
        <!-- Search -->
        <div class="mb-6 max-w-sm">
          <input
            v-model="search"
            type="search"
            placeholder="Search components..."
            class="input-base"
          />
        </div>

        <!-- Grid -->
        <div v-if="filtered.length > 0" class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
          <div
            v-for="c in filtered"
            :key="c.name"
            class="bg-white border border-gray-200 rounded-xl p-5 flex flex-col gap-3 hover:border-indigo-300 hover:shadow-sm transition-all cursor-pointer"
            @click="router.push(`/components/${c.name}`)"
          >
            <div class="flex items-center gap-3">
              <div class="w-10 h-10 rounded-lg bg-indigo-50 flex items-center justify-center shrink-0">
                <div :class="c.icon" class="text-indigo-600 text-xl"></div>
              </div>
              <div class="min-w-0">
                <h3 class="text-sm font-semibold text-gray-900">{{ c.label }}</h3>
                <span class="text-xs text-gray-400 font-mono">{{ c.name }}</span>
              </div>
            </div>
            <p class="text-sm text-gray-500 leading-relaxed">{{ c.description }}</p>
            <div class="mt-auto">
              <button
                class="text-xs px-3 py-1.5 rounded-md border border-indigo-200 text-indigo-600 bg-indigo-50 hover:bg-indigo-100 transition-colors"
                @click.stop="router.push(`/components/${c.name}`)"
              >
                Configure
              </button>
            </div>
          </div>
        </div>

        <p v-else class="text-sm text-gray-400 text-center py-12">
          No components match your search.
        </p>
      </template>
    </div>
  </div>
</template>
