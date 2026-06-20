<script setup lang="ts">
import { ref, computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { listComponents, getSettings } from '@/api/client'
import type { ComponentInfo } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()

const route = useRoute()
const router = useRouter()
// Mounted two ways: inside a theme workspace (/admin/themes/:slug/components)
// or as the top-level nav entry (/admin/components) — the latter edits the
// default theme's component configs.
const routeSlug = computed(() => route.params.slug as string | undefined)
const defaultTheme = ref('vanilla-base')
const themeSlug = computed(() => routeSlug.value ?? defaultTheme.value)
const search = ref('')
const components = ref<ComponentInfo[]>([])

const { loading, error } = usePageLoad(async () => {
  if (!routeSlug.value) {
    const s = await getSettings()
    defaultTheme.value = s.config.default_theme ?? 'vanilla-base'
  }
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
    <div class="px-8 py-5 bg-admin-surface border-b border-admin-border shrink-0">
      <h1 class="text-xl font-semibold text-admin-fg">{{ t('pages.componentsPage.heading') }}</h1>
      <p class="text-sm text-admin-muted mt-1">{{ t('pages.componentsPage.subheading') }}</p>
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
            :placeholder="t('pages.componentsPage.searchPlaceholder')"
            class="input-base"
          />
        </div>

        <!-- Grid -->
        <div v-if="filtered.length > 0" class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
          <div
            v-for="c in filtered"
            :key="c.name"
            class="bg-admin-surface border border-admin-border rounded-xl p-5 flex flex-col gap-3 hover:border-admin-accent hover:shadow-sm transition-all cursor-pointer"
            @click="router.push(`/admin/themes/${themeSlug}/components/${c.name}`)"
          >
            <div class="flex items-center gap-3">
              <div class="w-10 h-10 rounded-lg bg-admin-accent-soft flex items-center justify-center shrink-0">
                <div :class="c.icon" class="text-admin-accent text-xl"></div>
              </div>
              <div class="min-w-0">
                <h3 class="text-sm font-semibold text-admin-fg">{{ c.label }}</h3>
                <span class="text-xs text-admin-muted font-mono">{{ c.name }}</span>
              </div>
            </div>
            <p class="text-sm text-admin-muted leading-relaxed">{{ c.description }}</p>
          </div>
        </div>

        <p v-else class="text-sm text-admin-muted text-center py-12">
          {{ t('pages.componentsPage.noMatch') }}
        </p>
      </template>
    </div>
  </div>
</template>
