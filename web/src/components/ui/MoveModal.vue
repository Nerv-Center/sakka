<script setup lang="ts">
import { ref, watch, onMounted, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { PostEntry, SpaceInfo, CategoryInfo } from '@/api/types'
import { listSpaces, listCategories } from '@/api/client'
import { destinationCategories } from '@/api/categories'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import { spaceOptions } from '@/utils/space-options'
import BaseModal from './BaseModal.vue'

const { t } = useI18n()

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
    ? t('ui.moveModal.titleSingle', { title: props.posts[0]!.title })
    : t('ui.moveModal.titleMultiple', { count: props.posts.length })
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
    categories.value = destinationCategories(await listCategories(space))
  } catch {
    categories.value = []
  }
})
</script>

<template>
  <BaseModal :title="title" @close="emit('close')">
    <div class="px-5 py-4 flex flex-col gap-3">
      <p class="text-sm text-admin-muted">{{ t('ui.moveModal.chooseDestination') }}</p>

      <div class="flex flex-col gap-2">
        <label class="text-xs font-medium text-admin-muted">{{ t('ui.moveModal.space') }}</label>
        <SearchSelect v-model="selectedSpace" :options="spaceOptions(spaces)" :placeholder="t('ui.moveModal.selectSpace')" />
      </div>

      <div class="flex flex-col gap-2">
        <label class="text-xs font-medium text-admin-muted">{{ t('ui.moveModal.category') }}</label>
        <SearchSelect v-model="selectedCategory" :options="categories" :placeholder="t('ui.moveModal.selectCategory')" :disabled="!selectedSpace" />
      </div>
    </div>

    <template #footer>
      <button
        class="btn-secondary"
        :disabled="loading"
        @click="emit('close')"
      >
        {{ t('ui.moveModal.cancel') }}
      </button>
      <button
        class="btn-primary"
        :disabled="!canConfirm"
        @click="emit('confirm', selectedSpace, selectedCategory)"
      >
        {{ loading ? t('ui.moveModal.moving') : t('ui.moveModal.move') }}
      </button>
    </template>
  </BaseModal>
</template>
