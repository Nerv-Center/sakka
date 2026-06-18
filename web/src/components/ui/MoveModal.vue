<script setup lang="ts">
import { ref, watch, onMounted, computed } from 'vue'
import type { PostEntry, SpaceInfo, CategoryInfo } from '@/api/types'
import { listSpaces, listCategories } from '@/api/client'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import { spaceOptions } from '@/utils/space-options'
import BaseModal from './BaseModal.vue'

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
    ? `Move "${props.posts[0]!.title}"`
    : `Move ${props.posts.length} posts`
)

const canConfirm = computed(() =>
  selectedSpace.value !== '' && selectedCategory.value !== '' && !props.loading
)

onMounted(async () => {
  spaces.value = await listSpaces()

  // Pre-select current space/category if moving a single post
  if (props.posts.length === 1) {
    selectedSpace.value = props.posts[0]!.space
  }
})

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
</script>

<template>
  <BaseModal :title="title" @close="emit('close')">
    <div class="px-5 py-4 flex flex-col gap-3">
      <p class="text-sm text-admin-muted">Choose a destination:</p>

      <div class="flex flex-col gap-2">
        <label class="text-xs font-medium text-admin-muted">Space</label>
        <SearchSelect v-model="selectedSpace" :options="spaceOptions(spaces)" placeholder="Select space..." />
      </div>

      <div class="flex flex-col gap-2">
        <label class="text-xs font-medium text-admin-muted">Category</label>
        <SearchSelect v-model="selectedCategory" :options="categories" placeholder="Select category..." :disabled="!selectedSpace" />
      </div>
    </div>

    <template #footer>
      <button
        class="btn-secondary"
        :disabled="loading"
        @click="emit('close')"
      >
        Cancel
      </button>
      <button
        class="btn-primary"
        :disabled="!canConfirm"
        @click="emit('confirm', selectedSpace, selectedCategory)"
      >
        {{ loading ? 'Moving...' : 'Move' }}
      </button>
    </template>
  </BaseModal>
</template>
