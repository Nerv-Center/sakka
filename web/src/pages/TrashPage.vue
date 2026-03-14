<script setup lang="ts">
import { ref, computed } from 'vue'
import { listTrash, restorePost, permanentlyDelete } from '@/api/client'
import type { TrashedPost } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import BulkActionBar from '@/components/ui/BulkActionBar.vue'
import { useLocale } from '@/composables/useLocale'
import { usePageLoad } from '@/composables/usePageLoad'
import { useConfirmAction } from '@/composables/useConfirmAction'
import { useSelection } from '@/composables/useSelection'
import { toErrorMessage } from '@/utils/error'

const { formatRelative } = useLocale()

const items = ref<TrashedPost[]>([])
const error = ref('')

const { loading } = usePageLoad(async () => {
  items.value = await listTrash()
}, error)

const headerCount = computed(() => `${items.value.length} items`)

// --- Selection ---
function itemKey(p: TrashedPost) {
  return `${p.space}/${p.category}/${p.slug}`
}

const { selected, allSelected, toggleSelectAll, toggleSelect, clearSelection } =
  useSelection(() => items.value, itemKey)

// --- Restore ---
const restoring = ref(false)

async function restoreOne(post: TrashedPost) {
  restoring.value = true
  try {
    await restorePost(post.space, post.category, post.slug)
    items.value = items.value.filter(p => itemKey(p) !== itemKey(post))
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Restore failed')
  } finally {
    restoring.value = false
  }
}

async function restoreSelected() {
  restoring.value = true
  try {
    const toRestore = items.value.filter(p => selected.value.has(itemKey(p)))
    for (const p of toRestore) {
      await restorePost(p.space, p.category, p.slug)
    }
    const restoredKeys = new Set(toRestore.map(itemKey))
    items.value = items.value.filter(p => !restoredKeys.has(itemKey(p)))
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Restore failed')
  } finally {
    restoring.value = false
  }
}

// --- Permanent delete ---
const destroyAction = useConfirmAction<TrashedPost[]>()

function askDestroyOne(post: TrashedPost) {
  destroyAction.request([post])
}

function askDestroySelected() {
  const toDestroy = items.value.filter(p => selected.value.has(itemKey(p)))
  if (toDestroy.length > 0) destroyAction.request(toDestroy)
}

async function executeDestroy() {
  await destroyAction.execute(async (posts) => {
    try {
      for (const p of posts) {
        await permanentlyDelete(p.space, p.category, p.slug)
      }
      const destroyedKeys = new Set(posts.map(itemKey))
      items.value = items.value.filter(p => !destroyedKeys.has(itemKey(p)))
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'Delete failed')
      throw e
    }
  })
}

</script>

<template>
  <PageHeader title="Trash" :count="headerCount" />

  <div class="flex-1 overflow-y-auto p-8">
    <ErrorBanner v-if="error" :message="error" :dismissible="false" />

    <!-- Bulk action bar -->
    <BulkActionBar v-if="selected.size > 0" :count="selected.size" @clear="clearSelection">
      <button
        class="px-2.5 py-1 text-xs rounded-md bg-emerald-500 text-white hover:bg-emerald-600 cursor-pointer transition-colors border-none flex items-center gap-1"
        :disabled="restoring"
        @click="restoreSelected"
      >
        <div class="i-carbon-undo text-xs"></div>
        Restore
      </button>
      <button
        class="px-2.5 py-1 text-xs rounded-md bg-red-500 text-white hover:bg-red-600 cursor-pointer transition-colors border-none flex items-center gap-1"
        @click="askDestroySelected"
      >
        <div class="i-carbon-trash-can text-xs"></div>
        Delete permanently
      </button>
    </BulkActionBar>

    <!-- Loading -->
    <LoadingPlaceholder v-if="loading" text="Loading trash..." />

    <!-- Empty -->
    <EmptyState v-else-if="items.length === 0 && !error" icon="i-carbon-trash-can">
      Trash is empty.
    </EmptyState>

    <!-- Table -->
    <div v-else class="bg-white rounded-lg border border-gray-200 overflow-hidden">
      <table class="w-full text-sm">
        <thead>
          <tr class="border-b border-gray-200 bg-gray-50">
            <th class="py-2.5 px-3 w-8">
              <input
                type="checkbox"
                :checked="allSelected"
                class="accent-indigo-500 cursor-pointer"
                @change="toggleSelectAll"
              >
            </th>
            <th class="text-left py-2.5 px-4 font-medium text-gray-500">Title</th>
            <th class="text-left py-2.5 px-4 font-medium text-gray-500">Original location</th>
            <th class="text-left py-2.5 px-4 font-medium text-gray-500">Deleted</th>
            <th class="w-24"></th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="item in items"
            :key="itemKey(item)"
            class="border-b border-gray-100 hover:bg-gray-50 transition-colors"
            :class="selected.has(itemKey(item)) ? 'bg-indigo-50/50' : ''"
          >
            <td class="py-2.5 px-3">
              <input
                type="checkbox"
                :checked="selected.has(itemKey(item))"
                class="accent-indigo-500 cursor-pointer"
                @change="toggleSelect(item)"
              >
            </td>
            <td class="py-2.5 px-4">
              <span class="font-medium text-gray-900">{{ item.title }}</span>
              <div class="flex flex-wrap gap-1 mt-0.5">
                <span
                  v-for="tag in item.tags"
                  :key="tag"
                  class="inline-block px-1.5 py-0.5 rounded text-xs bg-gray-100 text-gray-500"
                >{{ tag }}</span>
              </div>
            </td>
            <td class="py-2.5 px-4 font-mono text-xs text-gray-500">
              {{ item.space }}/{{ item.category }}
            </td>
            <td class="py-2.5 px-4 text-gray-500 text-xs">
              {{ formatRelative(item.deleted_at) }}
            </td>
            <td class="py-2.5 px-4 text-right">
              <div class="flex items-center justify-end gap-0.5">
                <button
                  class="text-gray-400 hover:text-emerald-600 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-emerald-50 transition-colors"
                  :disabled="restoring"
                  @click="restoreOne(item)"
                  title="Restore"
                >
                  <div class="i-carbon-undo text-sm"></div>
                </button>
                <button
                  class="text-gray-400 hover:text-red-500 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-red-50 transition-colors"
                  @click.stop="askDestroyOne(item)"
                  title="Delete permanently"
                >
                  <div class="i-carbon-close text-sm"></div>
                </button>
              </div>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </div>

  <!-- Permanent delete confirmation -->
  <ConfirmModal
    v-if="destroyAction.pending.value"
    :title="destroyAction.pending.value.length === 1 ? 'Delete permanently' : `Delete ${destroyAction.pending.value.length} posts permanently`"
    :message="destroyAction.pending.value.length === 1
      ? `Permanently delete '${destroyAction.pending.value[0].title}'? This cannot be undone.`
      : `Permanently delete ${destroyAction.pending.value.length} posts? This cannot be undone.`"
    confirm-label="Delete permanently"
    :loading="destroyAction.loading.value"
    @confirm="executeDestroy"
    @close="destroyAction.cancel"
  />
</template>
