<script setup lang="ts">
import { ref, computed } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import { listComponents } from '@/api/client'
import type { ComponentInfo } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import { useI18n } from 'vue-i18n'
import EmptyState from '@/components/ui/EmptyState.vue'

const { t } = useI18n()

const route = useRoute()
// Mounted inside a theme workspace (/admin/themes/:slug/components);
// /admin/components redirects here for the default theme.
const themeSlug = computed(() => route.params.slug as string)
const search = ref('')
const components = ref<ComponentInfo[]>([])

const { loading, error } = usePageLoad(async () => {
  components.value = await listComponents()
})

const filtered = computed(() => {
  const q = search.value.toLowerCase()
  if (!q) return components.value
  return components.value.filter(
    c => c.name.includes(q) || c.label.toLowerCase().includes(q)
  )
})
</script>

<template>
  <div class="flex flex-col h-full">
    <PageHeader :title="t('pages.componentsPage.heading')" />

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
          <RouterLink
            v-for="c in filtered"
            :key="c.name"
            :to="`/admin/themes/${themeSlug}/components/${c.name}`"
            class="component-card no-underline bg-admin-surface border border-admin-border rounded-xl p-5 flex flex-col gap-3 hover:border-admin-accent hover:shadow-sm transition-all"
          >
            <div class="flex items-center gap-3">
              <div class="w-10 h-10 rounded-lg bg-admin-accent-soft flex items-center justify-center shrink-0">
                <div :class="c.icon" class="text-admin-accent text-xl"></div>
              </div>
              <h3 class="min-w-0 text-sm font-semibold text-admin-fg">{{ c.label }}</h3>
            </div>
          </RouterLink>
        </div>

        <EmptyState v-else compact>{{ t('pages.componentsPage.noMatch') }}</EmptyState>
      </template>
    </div>
  </div>
</template>

<style scoped>
.component-card:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
</style>
