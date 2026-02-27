<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { listTrash, restorePost, permanentlyDelete } from '../api/client'
import type { TrashedPost } from '../api/types'
import PageHeader from '../components/ui/PageHeader.vue'
import ErrorBanner from '../components/ui/ErrorBanner.vue'
import ConfirmModal from '../components/ui/ConfirmModal.vue'

const items = ref<TrashedPost[]>([])
const loading = ref(true)
const error = ref('')

onMounted(async () => {
  try {
    items.value = await listTrash()
  } catch (e: any) {
    error.value = e.message || 'Failed to load trash'
  } finally {
    loading.value = false
  }
})

const headerCount = computed(() => `${items.value.length} items`)

// --- Selection ---
function itemKey(p: TrashedPost) {
  return `${p.space}/${p.category}/${p.slug}`
}

const selected = ref(new Set<string>())
const allSelected = computed(() =>
  items.value.length > 0 && items.value.every(p => selected.value.has(itemKey(p)))
)

function toggleSelectAll() {
  if (allSelected.value) {
    selected.value = new Set()
  } else {
    selected.value = new Set(items.value.map(itemKey))
  }
}

function toggleSelect(post: TrashedPost) {
  const key = itemKey(post)
  const next = new Set(selected.value)
  if (next.has(key)) next.delete(key)
  else next.add(key)
  selected.value = next
}

// --- Restore ---
const restoring = ref(false)

async function restoreOne(post: TrashedPost) {
  restoring.value = true
  try {
    await restorePost(post.space, post.category, post.slug)
    items.value = items.value.filter(p => itemKey(p) !== itemKey(post))
    selected.value = new Set([...selected.value].filter(k => k !== itemKey(post)))
  } catch (e: any) {
    error.value = e.message || 'Restore failed'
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
    selected.value = new Set()
  } catch (e: any) {
    error.value = e.message || 'Restore failed'
  } finally {
    restoring.value = false
  }
}

// --- Permanent delete ---
const confirmDestroy = ref<TrashedPost[] | null>(null)
const destroying = ref(false)

function askDestroyOne(post: TrashedPost) {
  confirmDestroy.value = [post]
}

function askDestroySelected() {
  const toDestroy = items.value.filter(p => selected.value.has(itemKey(p)))
  if (toDestroy.length > 0) confirmDestroy.value = toDestroy
}

async function executeDestroy() {
  if (!confirmDestroy.value) return
  destroying.value = true
  try {
    for (const p of confirmDestroy.value) {
      await permanentlyDelete(p.space, p.category, p.slug)
    }
    const destroyedKeys = new Set(confirmDestroy.value.map(itemKey))
    items.value = items.value.filter(p => !destroyedKeys.has(itemKey(p)))
    selected.value = new Set([...selected.value].filter(k => !destroyedKeys.has(k)))
    confirmDestroy.value = null
  } catch (e: any) {
    error.value = e.message || 'Delete failed'
  } finally {
    destroying.value = false
  }
}

function formatDate(iso: string): string {
  if (!iso) return ''
  const d = new Date(iso)
  const now = Date.now()
  const diff = now - d.getTime()
  const mins = Math.floor(diff / 60000)
  if (mins < 1) return 'Just now'
  if (mins < 60) return `${mins}m ago`
  const hours = Math.floor(mins / 60)
  if (hours < 24) return `${hours}h ago`
  const days = Math.floor(hours / 24)
  if (days < 7) return `${days}d ago`
  return d.toLocaleDateString()
}
</script>

<template>
  <PageHeader title="Trash" :count="headerCount" />

  <div class="flex-1 overflow-y-auto p-8">
    <ErrorBanner v-if="error" :message="error" :dismissible="false" />

    <!-- Bulk action bar -->
    <div
      v-if="selected.size > 0"
      class="flex items-center gap-3 mb-3 px-3 py-2 bg-indigo-50 rounded-md border border-indigo-200"
    >
      <span class="text-sm text-indigo-700 font-medium">{{ selected.size }} selected</span>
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
      <button
        class="px-2.5 py-1 text-xs rounded-md border border-indigo-300 text-indigo-600 bg-white hover:bg-indigo-50 cursor-pointer transition-colors"
        @click="selected = new Set()"
      >
        Clear selection
      </button>
    </div>

    <!-- Loading -->
    <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">
      Loading trash...
    </div>

    <!-- Empty -->
    <div v-else-if="items.length === 0 && !error" class="text-sm text-gray-400 py-12 text-center">
      <div class="i-carbon-trash-can text-3xl mx-auto mb-3 text-gray-300"></div>
      Trash is empty.
    </div>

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
              {{ formatDate(item.deleted_at) }}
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
    v-if="confirmDestroy"
    :title="confirmDestroy.length === 1 ? 'Delete permanently' : `Delete ${confirmDestroy.length} posts permanently`"
    :message="confirmDestroy.length === 1
      ? `Permanently delete '${confirmDestroy[0].title}'? This cannot be undone.`
      : `Permanently delete ${confirmDestroy.length} posts? This cannot be undone.`"
    confirm-label="Delete permanently"
    :loading="destroying"
    @confirm="executeDestroy"
    @close="confirmDestroy = null"
  />
</template>
