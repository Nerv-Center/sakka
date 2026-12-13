<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useEditorState } from '@/composables/useEditorState'
import { createCategory } from '@/api/client'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import { spaceOptions } from '@/utils/space-options'

defineProps<{ zone: 'header' | 'panel' }>()

const { t } = useI18n()

const {
  selectedSpace, selectedCategory, customSlug, slug,
  slugManuallyEdited, slugEditing, isNew,
  allSpaces, categories, clientSlugify, title,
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
  <div class="flex items-center bg-admin-bg rounded-lg border border-admin-border px-1.5 py-1 gap-0.5 flex-wrap">
    <!-- Space -->
    <SearchSelect
      v-if="isNew"
      v-model="selectedSpace"
      :options="spaceOptions(allSpaces)"
      :placeholder="t('editor.locationBlock.spacePlaceholder')"
    />
    <span v-else class="px-2.5 py-1 text-xs rounded-md text-admin-fg font-medium">{{ spaceName }}</span>

    <span class="text-admin-muted text-sm select-none">/</span>

    <!-- Category -->
    <template v-if="isNew">
      <SearchSelect
        v-model="selectedCategory"
        :options="categories"
        :disabled="!selectedSpace"
        :placeholder="t('editor.locationBlock.categoryPlaceholder')"
      />
      <!-- New category -->
      <template v-if="selectedSpace">
        <template v-if="showNewCategory">
          <input
            v-model="newCategoryName"
            type="text"
            :placeholder="t('editor.locationBlock.namePlaceholder')"
            class="px-2 py-1 text-xs rounded-md border border-admin-border bg-admin-surface text-admin-fg outline-none focus:border-admin-accent w-24"
            @keydown.enter="handleCreateCategory"
            @keydown.escape="showNewCategory = false"
          >
          <button
            class="px-2 py-1 text-xs rounded-md bg-admin-accent text-admin-accent-fg hover:bg-admin-accent transition-colors disabled:opacity-50 border-none cursor-pointer"
            :disabled="!newCategoryName.trim() || creatingNewCategory"
            @click="handleCreateCategory"
          >{{ t('editor.locationBlock.add') }}</button>
        </template>
        <button
          v-else
          class="p-1 text-admin-muted hover:text-admin-accent-text bg-transparent border-none cursor-pointer rounded hover:bg-admin-accent-soft transition-colors"
          :title="t('editor.locationBlock.newCategory')"
          @click="showNewCategory = true"
        >
          <div class="i-carbon-add block text-xs"></div>
        </button>
      </template>
    </template>
    <span v-else class="px-2.5 py-1 text-xs rounded-md text-admin-fg font-medium">{{ categoryName }}</span>

    <span class="text-admin-muted text-sm select-none">/</span>

    <!-- Slug -->
    <template v-if="isNew">
      <input
        v-if="slugManuallyEdited"
        :value="customSlug"
        type="text"
        placeholder="custom-slug"
        class="flex-1 min-w-24 px-1.5 py-0.5 text-xs font-mono font-medium rounded border border-admin-accent bg-admin-surface text-admin-fg outline-none focus:border-admin-accent"
        @input="customSlug = clientSlugify(($event.target as HTMLInputElement).value)"
      >
      <span
        v-else
        class="flex-1 text-xs font-mono font-medium text-admin-muted cursor-pointer hover:text-admin-fg px-1.5 py-0.5 rounded hover:bg-admin-accent-soft transition-colors truncate"
        :title="t('editor.locationBlock.customizeSlug')"
        @click="slugManuallyEdited = true; customSlug = clientSlugify(title ?? '')"
      >{{ clientSlugify(title ?? '') || t('editor.locationBlock.untitled') }}</span>
      <button
        v-if="slugManuallyEdited"
        class="text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer p-0.5 rounded hover:bg-admin-accent-soft transition-colors"
        :title="t('editor.locationBlock.resetSlug')"
        @click="slugManuallyEdited = false; customSlug = ''"
      ><div class="i-carbon-reset block text-xs"></div></button>
    </template>
    <template v-else>
      <input
        v-if="slugEditing"
        :value="customSlug"
        type="text"
        class="flex-1 min-w-24 px-1.5 py-0.5 text-xs font-mono font-medium rounded border border-admin-warning-border bg-admin-warning-soft text-admin-fg outline-none focus:border-admin-warning"
        @input="customSlug = clientSlugify(($event.target as HTMLInputElement).value)"
      >
      <span
        v-else
        class="flex-1 text-xs font-mono font-medium text-admin-fg px-1.5 py-0.5 truncate"
      >{{ slug }}</span>
      <button
        v-if="!slugEditing"
        class="text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer p-0.5 rounded hover:bg-admin-accent-soft transition-colors"
        :title="t('editor.locationBlock.renameSlug')"
        @click="slugEditing = true; customSlug = slug"
      ><div class="i-carbon-edit block text-xs"></div></button>
      <button
        v-if="slugEditing"
        class="text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer p-0.5 rounded hover:bg-admin-accent-soft transition-colors"
        :title="t('editor.locationBlock.cancelRename')"
        @click="slugEditing = false; customSlug = ''"
      ><div class="i-carbon-close block text-xs"></div></button>
    </template>
  </div>
</template>
