<script setup lang="ts">
import { ref, computed } from 'vue'
import type { SpaceInfo, CategoryInfo, TagInfo } from '../api/types'
import TagInput from './TagInput.vue'

const props = defineProps<{
  slug: string
  allSpaces: SpaceInfo[]
  categories: CategoryInfo[]
  allTags: TagInfo[]
  isNew: boolean
}>()

const emit = defineEmits<{
  'create-category': [name: string]
}>()

// Two-way bound models (state lives in parent)
const title = defineModel<string>('title', { required: true })
const summary = defineModel<string>('summary', { required: true })
const tags = defineModel<string[]>('tags', { required: true })
const selectedSpace = defineModel<string>('selectedSpace', { required: true })
const selectedCategory = defineModel<string>('selectedCategory', { required: true })
const customSlug = defineModel<string>('customSlug', { required: true })
const slugManuallyEdited = defineModel<boolean>('slugManuallyEdited', { required: true })
const slugEditing = defineModel<boolean>('slugEditing', { required: true })

// Internal UI state
const showNewCategory = ref(false)
const newCategoryName = ref('')
const creatingNewCategory = ref(false)

// Slug helpers
function clientSlugify(s: string): string {
  return s.toLowerCase()
    .normalize('NFD').replace(/[\u0300-\u036f]/g, '')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .replace(/-{2,}/g, '-')
}

const isEditing = computed(() => !!props.slug)

const spaceName = computed(() => {
  const sp = props.allSpaces.find(s => s.slug === selectedSpace.value)
  return sp?.name ?? selectedSpace.value
})

const categoryName = computed(() => {
  const cat = props.categories.find(c => c.slug === selectedCategory.value)
  return cat?.name ?? selectedCategory.value
})

const effectiveSlug = computed(() => {
  if (isEditing.value) return slugEditing.value ? customSlug.value : props.slug
  return slugManuallyEdited.value ? customSlug.value : clientSlugify(title.value ?? '')
})

defineExpose({ effectiveSlug, clientSlugify })

function handleCreateCategory() {
  const name = newCategoryName.value.trim()
  if (!name) return
  creatingNewCategory.value = true
  emit('create-category', name)
  // Parent handles the async — we reset UI optimistically
  newCategoryName.value = ''
  showNewCategory.value = false
  creatingNewCategory.value = false
}
</script>

<template>
  <div class="px-6 py-4 bg-white border-b border-gray-200 shrink-0">
    <!-- Title -->
    <input
      v-model="title"
      type="text"
      placeholder="Post title"
      class="w-full text-2xl font-bold text-gray-900 border-none outline-none bg-transparent p-0 placeholder-gray-300"
    >

    <!-- Summary as subtitle -->
    <input
      v-model="summary"
      type="text"
      placeholder="Add a summary..."
      class="w-full mt-1 text-sm text-gray-500 italic border-none outline-none bg-transparent p-0 placeholder-gray-300"
    >

    <!-- Breadcrumb location bar -->
    <div class="mt-3 flex items-center bg-gray-50 rounded-lg border border-gray-200 px-1.5 py-1 gap-0.5 flex-wrap">
      <!-- Space -->
      <template v-if="isNew">
        <select
          v-model="selectedSpace"
          class="appearance-none px-2.5 py-1 text-xs rounded-md border border-gray-200 bg-white outline-none focus:border-indigo-400 cursor-pointer"
        >
          <option value="">Space...</option>
          <option v-for="sb in allSpaces" :key="sb.slug" :value="sb.slug">{{ sb.name }}</option>
        </select>
      </template>
      <span v-else class="px-2.5 py-1 text-xs rounded-md text-gray-600 font-medium">{{ spaceName }}</span>

      <span class="text-gray-300 text-sm select-none">/</span>

      <!-- Category -->
      <template v-if="isNew">
        <select
          v-model="selectedCategory"
          :disabled="!selectedSpace"
          class="appearance-none px-2.5 py-1 text-xs rounded-md border border-gray-200 bg-white outline-none focus:border-indigo-400 cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed"
        >
          <option value="">Category...</option>
          <option v-for="cat in categories" :key="cat.slug" :value="cat.slug">{{ cat.name }}</option>
        </select>
        <!-- New category -->
        <template v-if="selectedSpace">
          <template v-if="showNewCategory">
            <input
              v-model="newCategoryName"
              type="text"
              placeholder="Name..."
              class="px-2 py-1 text-xs rounded-md border border-gray-200 bg-white outline-none focus:border-indigo-400 w-24"
              @keydown.enter="handleCreateCategory"
              @keydown.escape="showNewCategory = false"
            >
            <button
              class="px-2 py-1 text-xs rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50 border-none cursor-pointer"
              :disabled="!newCategoryName.trim() || creatingNewCategory"
              @click="handleCreateCategory"
            >Add</button>
          </template>
          <button
            v-else
            class="p-1 text-gray-400 hover:text-indigo-500 bg-transparent border-none cursor-pointer rounded hover:bg-gray-100 transition-colors"
            title="New category"
            @click="showNewCategory = true"
          >
            <div class="i-carbon-add text-xs"></div>
          </button>
        </template>
      </template>
      <span v-else class="px-2.5 py-1 text-xs rounded-md text-gray-600 font-medium">{{ categoryName }}</span>

      <span class="text-gray-300 text-sm select-none">/</span>

      <!-- Slug -->
      <template v-if="isNew">
        <input
          v-if="slugManuallyEdited"
          :value="customSlug"
          type="text"
          placeholder="custom-slug"
          class="flex-1 min-w-24 px-1.5 py-0.5 text-xs font-mono font-medium rounded border border-indigo-300 bg-white outline-none focus:border-indigo-400"
          @input="customSlug = clientSlugify(($event.target as HTMLInputElement).value)"
        >
        <span
          v-else
          class="flex-1 text-xs font-mono font-medium text-gray-400 cursor-pointer hover:text-gray-600 px-1.5 py-0.5 rounded hover:bg-white transition-colors truncate"
          title="Click to customize slug"
          @click="slugManuallyEdited = true; customSlug = clientSlugify(title ?? '')"
        >{{ clientSlugify(title ?? '') || 'untitled' }}</span>
        <button
          v-if="slugManuallyEdited"
          class="text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-0.5 rounded hover:bg-white transition-colors"
          title="Reset to auto-generated"
          @click="slugManuallyEdited = false; customSlug = ''"
        ><div class="i-carbon-reset text-xs"></div></button>
      </template>
      <template v-else>
        <input
          v-if="slugEditing"
          :value="customSlug"
          type="text"
          class="flex-1 min-w-24 px-1.5 py-0.5 text-xs font-mono font-medium rounded border border-amber-300 bg-amber-50 outline-none focus:border-amber-400"
          @input="customSlug = clientSlugify(($event.target as HTMLInputElement).value)"
        >
        <span
          v-else
          class="flex-1 text-xs font-mono font-medium text-gray-700 px-1.5 py-0.5 truncate"
        >{{ slug }}</span>
        <button
          v-if="!slugEditing"
          class="text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-0.5 rounded hover:bg-white transition-colors"
          title="Rename slug"
          @click="slugEditing = true; customSlug = slug"
        ><div class="i-carbon-edit text-xs"></div></button>
        <button
          v-if="slugEditing"
          class="text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-0.5 rounded hover:bg-white transition-colors"
          title="Cancel rename"
          @click="slugEditing = false; customSlug = ''"
        ><div class="i-carbon-close text-xs"></div></button>
      </template>

    </div>

    <!-- Tags -->
    <div class="mt-3">
      <TagInput v-model="tags" :all-tags="allTags" />
    </div>
  </div>
</template>
