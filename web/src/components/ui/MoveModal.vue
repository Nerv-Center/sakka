<script setup lang="ts">
import { ref, watch, onMounted, onUnmounted, computed } from 'vue'
import type { PostEntry, SpaceInfo, CategoryInfo } from '../../api/types'
import { listSpaces, listCategories } from '../../api/client'

const props = defineProps<{
  posts: PostEntry[]
  loading?: boolean
}>()

const emit = defineEmits<{
  confirm: [space: string, category: string]
  close: []
}>()

const spaces = ref<SpaceInfo[]>([])
const categories = ref<CategoryInfo[]>([])
const selectedSpace = ref('')
const selectedCategory = ref('')

const title = computed(() =>
  props.posts.length === 1
    ? `Move "${props.posts[0].title}"`
    : `Move ${props.posts.length} posts`
)

const canConfirm = computed(() =>
  selectedSpace.value !== '' && selectedCategory.value !== '' && !props.loading
)

onMounted(async () => {
  document.addEventListener('keydown', handleKeydown)
  spaces.value = await listSpaces()

  // Pre-select current space/category if moving a single post
  if (props.posts.length === 1) {
    selectedSpace.value = props.posts[0].space
  }
})

onUnmounted(() => document.removeEventListener('keydown', handleKeydown))

watch(selectedSpace, async (space) => {
  selectedCategory.value = ''
  if (!space) {
    categories.value = []
    return
  }
  try {
    categories.value = await listCategories(space)
  } catch {
    categories.value = []
  }
})

function handleKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape') emit('close')
}
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-[9998] flex items-center justify-center">
      <!-- Backdrop -->
      <div class="absolute inset-0 bg-black/40" @mousedown="emit('close')"></div>

      <!-- Modal -->
      <div class="relative bg-white rounded-lg shadow-xl w-[400px] flex flex-col">
        <!-- Header -->
        <div class="px-5 py-4 border-b border-gray-200 flex items-center gap-3 shrink-0">
          <h2 class="text-sm font-semibold text-gray-900">{{ title }}</h2>
          <div class="flex-1"></div>
          <button
            class="text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-1"
            @click="emit('close')"
          >
            <div class="i-carbon-close text-lg"></div>
          </button>
        </div>

        <!-- Body -->
        <div class="px-5 py-4 flex flex-col gap-3">
          <p class="text-sm text-gray-600">Choose a destination:</p>

          <div class="flex flex-col gap-2">
            <label class="text-xs font-medium text-gray-500">Space</label>
            <select
              v-model="selectedSpace"
              class="px-2.5 py-1.5 text-sm rounded-md border border-gray-300 bg-white text-gray-700 outline-none focus:border-indigo-300"
            >
              <option value="">Select space...</option>
              <option v-for="s in spaces" :key="s.slug" :value="s.slug">{{ s.name }}</option>
            </select>
          </div>

          <div class="flex flex-col gap-2">
            <label class="text-xs font-medium text-gray-500">Category</label>
            <select
              v-model="selectedCategory"
              :disabled="!selectedSpace"
              class="px-2.5 py-1.5 text-sm rounded-md border border-gray-300 bg-white text-gray-700 outline-none focus:border-indigo-300 disabled:opacity-50"
            >
              <option value="">Select category...</option>
              <option v-for="c in categories" :key="c.slug" :value="c.slug">{{ c.name }}</option>
            </select>
          </div>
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
            class="px-3 py-1.5 text-sm rounded-md text-white cursor-pointer transition-colors disabled:opacity-60 bg-indigo-500 hover:bg-indigo-600"
            :disabled="!canConfirm"
            @click="emit('confirm', selectedSpace, selectedCategory)"
          >
            {{ loading ? 'Moving...' : 'Move' }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
