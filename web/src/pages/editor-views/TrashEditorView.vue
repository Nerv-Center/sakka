<script setup lang="ts">
import { ref } from 'vue'
import { listTrash, restorePost } from '@/api/client'
import type { TrashedPost } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import { useLocale } from '@/composables/useLocale'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'

const { formatRelative } = useLocale()

const items = ref<TrashedPost[]>([])
const error = ref('')
const restoring = ref<string | null>(null)

function itemKey(p: TrashedPost) {
  return `${p.space}/${p.category}/${p.slug}`
}

const { loading } = usePageLoad(async () => {
  items.value = await listTrash()
}, error)

async function restore(post: TrashedPost) {
  const key = itemKey(post)
  restoring.value = key
  try {
    await restorePost(post.space, post.category, post.slug)
    items.value = items.value.filter(p => itemKey(p) !== key)
  } catch (err: unknown) {
    error.value = toErrorMessage(err, 'Restore failed')
  } finally {
    restoring.value = null
  }
}
</script>

<template>
  <PageHeader title="Trash" />

  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" text="Loading trash..." />
    <ErrorBanner v-else-if="error" :message="error" @dismiss="error = ''" />

    <div v-else class="max-w-3xl mx-auto">
      <p class="text-sm text-gray-500 mb-6">
        Restore posts you removed by mistake. Permanent deletion is handled by admins.
      </p>

      <section v-if="items.length" class="bg-white rounded-lg border border-gray-200 divide-y divide-gray-100">
        <div
          v-for="p in items"
          :key="itemKey(p)"
          class="flex items-center gap-3 px-4 py-3"
        >
          <div class="flex-1 min-w-0">
            <div class="text-sm text-gray-900 truncate">{{ p.title }}</div>
            <div class="text-xs text-gray-400 font-mono">{{ p.space }}/{{ p.category }}</div>
          </div>
          <div class="text-xs text-gray-400">{{ formatRelative(p.deleted_at) }}</div>
          <button
            class="px-3 py-1.5 text-xs font-medium rounded-md bg-emerald-50 text-emerald-600 border-none cursor-pointer hover:bg-emerald-100 disabled:opacity-50 transition-colors"
            :disabled="restoring === itemKey(p)"
            @click="restore(p)"
          >
            {{ restoring === itemKey(p) ? 'Restoring...' : 'Restore' }}
          </button>
        </div>
      </section>

      <EmptyState v-else icon="i-carbon-trash-can">
        Trash is empty.
      </EmptyState>
    </div>
  </div>
</template>
