<script setup lang="ts">
import { ref, watch, onMounted, onUnmounted, computed } from 'vue'
import type { SpaceInfo, CategoryInfo } from '../../api/types'
import { listSpaces, listCategories, createCategory } from '../../api/client'
import SearchSelect from '../SearchSelect.vue'

const props = defineProps<{
  initialSpace?: string
  initialCategory?: string
}>()

const emit = defineEmits<{
  confirm: [space: string, category: string]
  close: []
}>()

const spaces = ref<SpaceInfo[]>([])
const categories = ref<CategoryInfo[]>([])
const selectedSpace = ref('')
const selectedCategory = ref('')

// Inline category creation
const showNewCategory = ref(false)
const newCategoryName = ref('')
const creatingNewCategory = ref(false)

const canConfirm = computed(() =>
  selectedSpace.value !== '' && selectedCategory.value !== ''
)

const hasNoSpaces = computed(() => spaces.value.length === 0)

onMounted(async () => {
  document.addEventListener('keydown', handleKeydown)
  spaces.value = await listSpaces()

  if (spaces.value.length === 1) {
    selectedSpace.value = spaces.value[0].slug
  } else if (props.initialSpace) {
    const match = spaces.value.find(s => s.slug === props.initialSpace)
    if (match) selectedSpace.value = match.slug
  }
})

onUnmounted(() => document.removeEventListener('keydown', handleKeydown))

watch(selectedSpace, async (space) => {
  selectedCategory.value = ''
  showNewCategory.value = false
  newCategoryName.value = ''
  if (!space) {
    categories.value = []
    return
  }
  try {
    categories.value = await listCategories(space)
    // Auto-select initial category if it matches
    if (props.initialCategory) {
      const match = categories.value.find(c => c.slug === props.initialCategory)
      if (match) selectedCategory.value = match.slug
    }
  } catch {
    categories.value = []
  }
})

async function handleCreateCategory() {
  const name = newCategoryName.value.trim()
  if (!name || !selectedSpace.value) return
  creatingNewCategory.value = true
  try {
    const cat = await createCategory(selectedSpace.value, { name })
    categories.value.push(cat)
    selectedCategory.value = cat.slug
  } catch { /* user can retry */ }
  newCategoryName.value = ''
  showNewCategory.value = false
  creatingNewCategory.value = false
}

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
          <h2 class="text-sm font-semibold text-gray-900">New Post</h2>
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
          <template v-if="hasNoSpaces">
            <p class="text-sm text-gray-500 py-4 text-center">
              No spaces yet.
              <router-link to="/spaces" class="text-indigo-500 hover:text-indigo-700" @click="emit('close')">
                Create a space
              </router-link>
              first.
            </p>
          </template>

          <template v-else>
            <p class="text-sm text-gray-600">Choose where to create your post:</p>

            <div class="flex flex-col gap-2">
              <label class="text-xs font-medium text-gray-500">Space</label>
              <SearchSelect v-model="selectedSpace" :options="spaces" placeholder="Select space..." />
            </div>

            <div class="flex flex-col gap-2">
              <div class="flex items-center gap-1">
                <label class="text-xs font-medium text-gray-500">Category</label>
                <button
                  v-if="selectedSpace && !showNewCategory"
                  class="p-0.5 text-gray-400 hover:text-indigo-500 bg-transparent border-none cursor-pointer rounded hover:bg-gray-100 transition-colors"
                  title="New category"
                  @click="showNewCategory = true"
                >
                  <div class="i-carbon-add text-xs"></div>
                </button>
              </div>
              <SearchSelect v-model="selectedCategory" :options="categories" placeholder="Select category..." :disabled="!selectedSpace" />

              <!-- Inline new category -->
              <div v-if="showNewCategory" class="flex items-center gap-2">
                <input
                  v-model="newCategoryName"
                  type="text"
                  placeholder="Category name..."
                  class="flex-1 px-2.5 py-1.5 text-sm rounded-md border border-gray-200 bg-white outline-none focus:border-indigo-400"
                  @keydown.enter="handleCreateCategory"
                  @keydown.escape.stop="showNewCategory = false"
                >
                <button
                  class="px-2.5 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50 border-none cursor-pointer"
                  :disabled="!newCategoryName.trim() || creatingNewCategory"
                  @click="handleCreateCategory"
                >Add</button>
                <button
                  class="text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-1"
                  @click="showNewCategory = false; newCategoryName = ''"
                >
                  <div class="i-carbon-close text-sm"></div>
                </button>
              </div>
            </div>
          </template>
        </div>

        <!-- Footer -->
        <div class="px-5 py-3 border-t border-gray-100 flex justify-end gap-2 shrink-0">
          <button class="btn-secondary" @click="emit('close')">
            Cancel
          </button>
          <button
            class="btn-primary"
            :disabled="!canConfirm"
            @click="emit('confirm', selectedSpace, selectedCategory)"
          >
            Create
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
