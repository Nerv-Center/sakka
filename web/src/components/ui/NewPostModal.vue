<script setup lang="ts">
import { ref, watch, onMounted, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { SpaceInfo, CategoryInfo } from '@/api/types'
import { listSpaces, listCategories, createCategory } from '@/api/client'
import { destinationCategories } from '@/api/categories'
import { useAuth } from '@/composables/useAuth'
import { getWritableSpaceSlugs } from '@/composables/useSpaceRole'
import { spaceOptions } from '@/utils/space-options'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import BaseModal from './BaseModal.vue'
import EmptyState from '@/components/ui/EmptyState.vue'

const { t } = useI18n()

const props = defineProps<{
  initialSpace?: string
  initialCategory?: string
}>()

const emit = defineEmits<{
  confirm: [space: string, category: string]
  close: []
}>()

const { isAdmin } = useAuth()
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
  const all = await listSpaces()
  // Filter to spaces where the user has write role. Admins skip the lookup
  // because they always pass the backend gate. Showing unwritable spaces
  // here would create the same dead-end the button gating prevents.
  if (isAdmin.value) {
    spaces.value = all
  } else {
    const writable = await getWritableSpaceSlugs(all.map(s => s.slug))
    spaces.value = all.filter(s => writable.has(s.slug))
  }

  if (spaces.value.length === 1) {
    selectedSpace.value = spaces.value[0]!.slug
  } else if (props.initialSpace) {
    const match = spaces.value.find(s => s.slug === props.initialSpace)
    if (match) selectedSpace.value = match.slug
  }
})

watch(selectedSpace, async (space) => {
  selectedCategory.value = ''
  showNewCategory.value = false
  newCategoryName.value = ''
  if (!space) {
    categories.value = []
    return
  }
  try {
    categories.value = destinationCategories(await listCategories(space))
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
</script>

<template>
  <BaseModal :title="t('ui.newPostModal.title')" @close="emit('close')">
    <div class="px-5 py-4 flex flex-col gap-3">
      <template v-if="hasNoSpaces">
        <EmptyState compact>
          {{ t('ui.newPostModal.noSpaces') }}
          <router-link to="/spaces" class="text-admin-accent hover:text-admin-accent" @click="emit('close')">
            {{ t('ui.newPostModal.createSpace') }}
          </router-link>
          {{ t('ui.newPostModal.first') }}
        </EmptyState>
      </template>

      <template v-else>
        <p class="text-sm text-admin-muted">{{ t('ui.newPostModal.chooseLocation') }}</p>

        <div class="flex flex-col gap-2">
          <label class="text-xs font-medium text-admin-muted">{{ t('ui.newPostModal.space') }}</label>
          <SearchSelect v-model="selectedSpace" :options="spaceOptions(spaces)" :placeholder="t('ui.newPostModal.selectSpace')" />
        </div>

        <div class="flex flex-col gap-2">
          <div class="flex items-center gap-1">
            <label class="text-xs font-medium text-admin-muted">{{ t('ui.newPostModal.category') }}</label>
            <button
              v-if="selectedSpace && !showNewCategory"
              class="p-0.5 text-admin-muted hover:text-admin-accent-text bg-transparent border-none cursor-pointer rounded hover:bg-admin-accent-soft transition-colors"
              :title="t('ui.newPostModal.newCategory')"
              @click="showNewCategory = true"
            >
              <div class="i-carbon-add block text-xs"></div>
            </button>
          </div>
          <SearchSelect v-model="selectedCategory" :options="categories" :placeholder="t('ui.newPostModal.selectCategory')" :disabled="!selectedSpace" />

          <!-- Inline new category. Escape drops the field; prevent keeps the
               modal <dialog> from closing on it too. -->
          <div v-if="showNewCategory" class="flex items-center gap-2">
            <input
              v-model="newCategoryName"
              type="text"
              :placeholder="t('ui.newPostModal.categoryNamePlaceholder')"
              class="flex-1 px-2.5 py-1.5 text-sm rounded-md border border-admin-border bg-admin-surface outline-none focus:border-admin-accent"
              @keydown.enter="handleCreateCategory"
              @keydown.escape.prevent.stop="showNewCategory = false"
            >
            <button
              class="px-2.5 py-1.5 text-sm rounded-md bg-admin-accent text-admin-accent-fg hover:bg-admin-accent transition-colors disabled:opacity-50 border-none cursor-pointer"
              :disabled="!newCategoryName.trim() || creatingNewCategory"
              @click="handleCreateCategory"
            >{{ t('ui.newPostModal.add') }}</button>
            <button
              class="text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer p-1"
              @click="showNewCategory = false; newCategoryName = ''"
            >
              <div class="i-carbon-close block text-sm"></div>
            </button>
          </div>
        </div>
      </template>
    </div>

    <template #footer>
      <button class="btn-secondary" @click="emit('close')">
        {{ t('ui.newPostModal.cancel') }}
      </button>
      <button
        class="btn-primary"
        :disabled="!canConfirm"
        @click="emit('confirm', selectedSpace, selectedCategory)"
      >
        {{ t('ui.newPostModal.create') }}
      </button>
    </template>
  </BaseModal>
</template>
