<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { TagInfo } from '@/api/types'
import BaseModal from './ui/BaseModal.vue'
import EmptyState from '@/components/ui/EmptyState.vue'

const props = defineProps<{
  allTags: TagInfo[]
  includeTags: string[]
  excludeTags: string[]
}>()

const emit = defineEmits<{
  'update:includeTags': [tags: string[]]
  'update:excludeTags': [tags: string[]]
  close: []
}>()

const { t } = useI18n()
const search = ref('')

const filteredTags = computed(() => {
  const q = search.value.toLowerCase().trim()
  if (!q) return props.allTags
  return props.allTags.filter(t => t.name.toLowerCase().includes(q))
})

function getState(tag: string): 'neutral' | 'include' | 'exclude' {
  if (props.includeTags.includes(tag)) return 'include'
  if (props.excludeTags.includes(tag)) return 'exclude'
  return 'neutral'
}

function cycleTag(tag: string) {
  const state = getState(tag)
  if (state === 'neutral') {
    emit('update:includeTags', [...props.includeTags, tag])
  } else if (state === 'include') {
    emit('update:includeTags', props.includeTags.filter(t => t !== tag))
    emit('update:excludeTags', [...props.excludeTags, tag])
  } else {
    emit('update:excludeTags', props.excludeTags.filter(t => t !== tag))
  }
}

function removeInclude(tag: string) {
  emit('update:includeTags', props.includeTags.filter(t => t !== tag))
}

function removeExclude(tag: string) {
  emit('update:excludeTags', props.excludeTags.filter(t => t !== tag))
}

function clearAll() {
  emit('update:includeTags', [])
  emit('update:excludeTags', [])
}

const hasSelections = computed(() =>
  props.includeTags.length > 0 || props.excludeTags.length > 0
)
</script>

<template>
  <BaseModal :title="t('components.tagFilterModal.title')" max-height="70vh" @close="emit('close')">
    <template #header-actions>
      <button
        v-if="hasSelections"
        class="text-xs text-admin-muted hover:text-admin-muted bg-transparent border-none cursor-pointer underline"
        @click="clearAll"
      >
        {{ t('components.tagFilterModal.clearAll') }}
      </button>
    </template>

    <!-- Search -->
    <div class="px-5 py-3 border-b border-admin-border shrink-0">
      <div class="relative">
        <div class="i-carbon-search absolute left-2.5 top-1/2 -translate-y-1/2 text-admin-muted text-sm pointer-events-none"></div>
        <input
          v-model="search"
          data-search
          type="text"
          :placeholder="t('components.tagFilterModal.searchPlaceholder')"
          class="w-full pl-8 pr-3 py-1.5 text-xs rounded border border-admin-border bg-admin-surface outline-none focus:border-admin-accent"
          autofocus
        >
      </div>
    </div>

    <!-- Tag list -->
    <div class="flex-1 overflow-y-auto py-1">
      <EmptyState v-if="filteredTags.length === 0" compact>{{ t('components.tagFilterModal.noTagsFound') }}</EmptyState>
      <button
        v-for="tag in filteredTags"
        :key="tag.name"
        class="w-full flex items-center gap-2.5 px-5 py-2 text-left border-none cursor-pointer transition-colors text-sm"
        :class="{
          'bg-admin-success-soft text-admin-success-text hover:ring-1 hover:ring-inset hover:ring-current': getState(tag.name) === 'include',
          'bg-admin-danger-soft text-admin-danger-text hover:ring-1 hover:ring-inset hover:ring-current': getState(tag.name) === 'exclude',
          'bg-transparent text-admin-fg hover:bg-admin-accent-soft': getState(tag.name) === 'neutral',
        }"
        :title="getState(tag.name) === 'neutral' ? t('components.tagFilterModal.clickToInclude') : getState(tag.name) === 'include' ? t('components.tagFilterModal.clickToExclude') : t('components.tagFilterModal.clickToClear')"
        @click="cycleTag(tag.name)"
      >
        <!-- State icon -->
        <div
          class="w-4 h-4 shrink-0 flex items-center justify-center"
        >
          <div
            v-if="getState(tag.name) === 'include'"
            class="i-carbon-checkmark text-admin-success-text text-sm"
          ></div>
          <div
            v-else-if="getState(tag.name) === 'exclude'"
            class="i-carbon-close text-admin-danger-text text-sm"
          ></div>
          <div
            v-else
            class="w-2 h-2 rounded-full border border-admin-border"
          ></div>
        </div>

        <!-- Tag name -->
        <span class="flex-1 truncate">{{ tag.name }}</span>

        <!-- Count -->
        <span
          class="text-xs shrink-0"
          :class="{
            'text-admin-success-text': getState(tag.name) === 'include',
            'text-admin-danger-text': getState(tag.name) === 'exclude',
            'text-admin-muted': getState(tag.name) === 'neutral',
          }"
        >{{ tag.count }}</span>
      </button>
    </div>

    <!-- Active selections (custom footer — in default slot, not #footer) -->
    <div
      v-if="hasSelections"
      class="px-5 py-3 border-t border-admin-border shrink-0"
    >
      <div class="flex flex-wrap gap-1.5">
        <span
          v-for="tag in includeTags"
          :key="'inc-' + tag"
          class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-admin-success-soft text-admin-success-text"
        >
          +{{ tag }}
          <button
            class="bg-transparent border-none cursor-pointer p-0 text-xs leading-none"
            @click.stop="removeInclude(tag)"
          >&times;</button>
        </span>
        <span
          v-for="tag in excludeTags"
          :key="'exc-' + tag"
          class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-admin-danger-soft text-admin-danger-text"
        >
          -{{ tag }}
          <button
            class="bg-transparent border-none cursor-pointer p-0 text-xs leading-none"
            @click.stop="removeExclude(tag)"
          >&times;</button>
        </span>
      </div>
    </div>
  </BaseModal>
</template>
