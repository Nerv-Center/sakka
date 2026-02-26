<script setup lang="ts">
import { ref, computed, watch, onMounted, onUnmounted } from 'vue'
import type { CategoryInfo, PostInfo, SpaceInfo } from '../api/types'
import { listCategories } from '../api/client'

const props = defineProps<{
  category: CategoryInfo
  posts: PostInfo[]
  spaces: SpaceInfo[]
  currentSpace: string
  loading?: boolean
}>()

const emit = defineEmits<{
  confirm: [selectedSlugs: string[], targetSpace?: string, targetCategory?: string]
  close: []
}>()

// Selection state
const selected = ref(new Set<string>())

function togglePost(slug: string) {
  const s = new Set(selected.value)
  if (s.has(slug)) s.delete(slug)
  else s.add(slug)
  selected.value = s
}

const allSelected = computed(() =>
  props.posts.length > 0 && selected.value.size === props.posts.length,
)

function toggleAll() {
  if (allSelected.value) {
    selected.value = new Set()
  } else {
    selected.value = new Set(props.posts.map(p => p.slug))
  }
}

const remainingCount = computed(() => props.posts.length - selected.value.size)

// Destination picker (cascading space → category)
const targetSpace = ref(props.currentSpace)
const targetCategories = ref<CategoryInfo[]>([])
const targetCategory = ref('')
const loadingCategories = ref(false)

async function loadCategories(spaceSlug: string) {
  loadingCategories.value = true
  try {
    const cats = await listCategories(spaceSlug)
    // Exclude the category being deleted (if same space)
    targetCategories.value = spaceSlug === props.currentSpace
      ? cats.filter(c => c.slug !== props.category.slug)
      : cats
    targetCategory.value = targetCategories.value[0]?.slug ?? ''
  } catch {
    targetCategories.value = []
    targetCategory.value = ''
  } finally {
    loadingCategories.value = false
  }
}

watch(targetSpace, (s) => loadCategories(s), { immediate: true })

// Confirm handler
function handleConfirm() {
  const slugs = [...selected.value]
  if (slugs.length > 0 && targetCategory.value) {
    emit(
      'confirm',
      slugs,
      targetSpace.value !== props.currentSpace ? targetSpace.value : undefined,
      targetCategory.value,
    )
  } else {
    // No selection → all posts go to general
    emit('confirm', [])
  }
}

function handleKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape') emit('close')
}

onMounted(() => document.addEventListener('keydown', handleKeydown))
onUnmounted(() => document.removeEventListener('keydown', handleKeydown))
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-[9998] flex items-center justify-center">
      <div class="absolute inset-0 bg-black/40" @mousedown="emit('close')"></div>

      <div class="relative bg-white rounded-lg shadow-xl w-[480px] max-h-[80vh] flex flex-col">
        <!-- Header -->
        <div class="px-5 py-4 border-b border-gray-200 flex items-center gap-3 shrink-0">
          <h2 class="text-sm font-semibold text-gray-900">Delete "{{ category.name }}"</h2>
          <div class="flex-1"></div>
          <button
            class="text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-1"
            @click="emit('close')"
          >
            <div class="i-carbon-close text-lg"></div>
          </button>
        </div>

        <!-- Body -->
        <div class="px-5 py-4 space-y-3 overflow-y-auto">
          <p class="text-sm text-gray-600">
            {{ posts.length }} post{{ posts.length === 1 ? '' : 's' }} will be redistributed.
          </p>

          <!-- Post list with checkboxes -->
          <div class="border border-gray-200 rounded-md divide-y divide-gray-100 max-h-[240px] overflow-y-auto">
            <!-- Select all -->
            <label class="flex items-center gap-2 px-3 py-2 cursor-pointer hover:bg-gray-50 sticky top-0 bg-white border-b border-gray-200 z-10">
              <input
                type="checkbox"
                :checked="allSelected"
                :indeterminate="selected.size > 0 && !allSelected"
                class="accent-indigo-500"
                @change="toggleAll"
              >
              <span class="text-xs font-medium text-gray-500">Select all</span>
            </label>

            <!-- Individual posts -->
            <label
              v-for="post in posts"
              :key="post.slug"
              class="flex items-center gap-2 px-3 py-2 cursor-pointer hover:bg-gray-50"
            >
              <input
                type="checkbox"
                :checked="selected.has(post.slug)"
                class="accent-indigo-500"
                @change="togglePost(post.slug)"
              >
              <span class="text-sm text-gray-900 truncate flex-1">{{ post.title }}</span>
              <span class="text-[10px] text-gray-400 whitespace-nowrap">{{ post.date }}</span>
              <span
                v-if="post.draft"
                class="text-[10px] px-1.5 py-0.5 rounded bg-amber-100 text-amber-700"
              >Draft</span>
            </label>
          </div>

          <!-- Destination picker (only when posts are selected) -->
          <template v-if="selected.size > 0">
            <p class="text-xs font-medium text-gray-500">
              Move {{ selected.size }} selected to:
            </p>
            <div class="flex items-center gap-2">
              <select
                v-if="spaces.length > 1"
                v-model="targetSpace"
                class="flex-1 px-2 py-1 text-sm rounded border border-gray-300 bg-white outline-none focus:border-indigo-400"
              >
                <option
                  v-for="s in spaces"
                  :key="s.slug"
                  :value="s.slug"
                >{{ s.name }}</option>
              </select>
              <select
                v-model="targetCategory"
                class="flex-1 px-2 py-1 text-sm rounded border border-gray-300 bg-white outline-none focus:border-indigo-400"
                :disabled="loadingCategories || targetCategories.length === 0"
              >
                <option
                  v-for="cat in targetCategories"
                  :key="cat.slug"
                  :value="cat.slug"
                >{{ cat.name }} ({{ cat.post_count }})</option>
              </select>
            </div>
          </template>

          <!-- Remaining info -->
          <p v-if="selected.size === 0" class="text-xs text-gray-400">
            All {{ posts.length }} post{{ posts.length === 1 ? '' : 's' }} will be moved to General.
          </p>
          <p v-else-if="remainingCount > 0" class="text-xs text-gray-400">
            {{ remainingCount }} remaining post{{ remainingCount === 1 ? '' : 's' }} will be moved to General.
          </p>
        </div>

        <!-- Footer -->
        <div class="px-5 py-3 border-t border-gray-100 flex justify-end gap-2 shrink-0">
          <button
            class="px-3 py-1.5 text-sm rounded-md border border-gray-300 text-gray-600 bg-white hover:bg-gray-50 cursor-pointer transition-colors"
            :disabled="loading"
            @click="emit('close')"
          >
            Cancel
          </button>
          <button
            class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 cursor-pointer transition-colors disabled:opacity-60"
            :disabled="loading || (selected.size > 0 && !targetCategory)"
            @click="handleConfirm"
          >
            {{ loading ? 'Deleting...' : 'Move & Delete' }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
