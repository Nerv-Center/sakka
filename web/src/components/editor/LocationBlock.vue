<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { useEditorState } from '@/composables/useEditorState'
import { createCategory, listPosts } from '@/api/client'
import SearchSelect from '@/components/ui/SearchSelect.vue'

defineProps<{ zone: 'header' | 'panel' }>()

const {
  selectedSpace, selectedCategory, customSlug, slug,
  slugManuallyEdited, slugEditing, isEditing, isNew,
  allSpaces, categories, effectiveSlug, clientSlugify, title,
  parentCategory, parentSlug,
} = useEditorState()

const showNewCategory = ref(false)
const newCategoryName = ref('')
const creatingNewCategory = ref(false)

const spaceName = computed(() => {
  const sp = allSpaces.value.find(s => s.slug === selectedSpace.value)
  return sp?.name ?? selectedSpace.value
})

const categoryName = computed(() => {
  const cat = categories.value.find(c => c.slug === selectedCategory.value)
  return cat?.name ?? selectedCategory.value
})

/** Whether the current space is a wiki */
const isWiki = computed(() => {
  const sp = allSpaces.value.find(s => s.slug === selectedSpace.value)
  return sp?.space_type === 'wiki'
})

// --- Parent page picker (wiki only) ---

const spacePages = ref<{ name: string; slug: string }[]>([])
const loadingPages = ref(false)

/** Load pages in the current space+category for the parent picker */
async function loadSpacePages() {
  if (!selectedSpace.value || !selectedCategory.value) {
    spacePages.value = []
    return
  }
  loadingPages.value = true
  try {
    const posts = await listPosts(selectedSpace.value, selectedCategory.value)
    // Exclude the current page (can't be its own parent)
    spacePages.value = posts
      .filter(p => p.slug !== slug.value)
      .map(p => ({ name: p.title, slug: p.slug }))
      .sort((a, b) => a.name.localeCompare(b.name))
  } catch { /* ignore */ }
  loadingPages.value = false
}

// Reload pages when space or category changes
watch([() => selectedSpace.value, () => selectedCategory.value], () => {
  if (isWiki.value) loadSpacePages()
  else spacePages.value = []
}, { immediate: true })

// The picker only lists pages in the current space+category, so the picked
// parent's category equals the post's category. Storing both fields keeps the
// payload aligned with the engine's parent_category + parent_slug pair.
const parentModel = computed({
  get: () => parentSlug.value ?? '',
  set: (v: string) => {
    if (v) {
      parentCategory.value = selectedCategory.value || null
      parentSlug.value = v
    } else {
      parentCategory.value = null
      parentSlug.value = null
    }
  },
})

// --- Category creation ---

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
</script>

<template>
  <div class="flex items-center bg-gray-50 rounded-lg border border-gray-200 px-1.5 py-1 gap-0.5 flex-wrap">
    <!-- Space -->
    <SearchSelect
      v-if="isNew"
      v-model="selectedSpace"
      :options="allSpaces"
      placeholder="Space..."
    />
    <span v-else class="px-2.5 py-1 text-xs rounded-md text-gray-600 font-medium">{{ spaceName }}</span>

    <span class="text-gray-300 text-sm select-none">/</span>

    <!-- Category -->
    <template v-if="isNew">
      <SearchSelect
        v-model="selectedCategory"
        :options="categories"
        :disabled="!selectedSpace"
        placeholder="Category..."
      />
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

    <!-- Parent page (wiki only) -->
    <template v-if="isWiki && selectedCategory">
      <span class="text-gray-300 text-sm select-none ml-1">⊳</span>
      <SearchSelect
        v-model="parentModel"
        :options="spacePages"
        placeholder="Parent page..."
        icon="i-carbon-tree-view"
      />
    </template>
  </div>
</template>
