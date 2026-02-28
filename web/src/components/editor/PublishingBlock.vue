<script setup lang="ts">
import { useEditorState } from '../../composables/useEditorState'
import { useLocale } from '../../composables/useLocale'

const props = defineProps<{ zone: 'header' | 'panel' }>()

const { draft, versionNote, date, isEditing } = useEditorState()
const { t, formatDate } = useLocale()
</script>

<template>
  <!-- Header mode: compact inline row -->
  <template v-if="props.zone === 'header'">
    <div class="flex items-center gap-3">
      <button
        class="text-xs px-2.5 py-1 rounded-full border cursor-pointer transition-colors flex items-center gap-1.5"
        :class="draft
          ? 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'
          : 'border-emerald-400 text-emerald-600 bg-emerald-50 hover:bg-emerald-100'"
        @click="draft = !draft"
      >
        <span class="inline-block w-1.5 h-1.5 rounded-full" :class="draft ? 'bg-gray-400' : 'bg-emerald-500'"></span>
        {{ draft ? 'Draft' : 'Published' }}
      </button>

      <input
        v-if="isEditing"
        type="text"
        v-model="versionNote"
        placeholder="Version note (optional)"
        class="text-xs px-2 py-1 rounded-md border border-gray-200 bg-white text-gray-600 w-48 outline-none focus:border-indigo-300 placeholder:text-gray-300"
      />

      <span v-if="isEditing" class="text-xs text-gray-400">{{ t('created') }} {{ formatDate(date) }}</span>
    </div>
  </template>

  <!-- Panel mode: labeled section -->
  <template v-else>
    <div class="p-3 space-y-3">
      <!-- Status -->
      <div>
        <label class="text-xs font-medium text-gray-500 mb-1.5 block">Status</label>
        <button
          class="text-sm px-3 py-1.5 rounded-md border cursor-pointer transition-colors flex items-center gap-2 w-full"
          :class="draft
            ? 'border-gray-300 text-gray-600 bg-white hover:bg-gray-50'
            : 'border-emerald-400 text-emerald-700 bg-emerald-50 hover:bg-emerald-100'"
          @click="draft = !draft"
        >
          <span class="inline-block w-2 h-2 rounded-full" :class="draft ? 'bg-gray-400' : 'bg-emerald-500'"></span>
          {{ draft ? 'Draft' : 'Published' }}
        </button>
      </div>

      <!-- Created date -->
      <div v-if="isEditing">
        <label class="text-xs font-medium text-gray-500 mb-1 block">{{ t('created') }}</label>
        <span class="text-sm text-gray-700">{{ formatDate(date) }}</span>
      </div>

      <!-- Version note -->
      <div v-if="isEditing">
        <label class="text-xs font-medium text-gray-500 mb-1.5 block">Version Note</label>
        <input
          type="text"
          v-model="versionNote"
          placeholder="Describe this change..."
          class="w-full text-sm px-2.5 py-1.5 rounded-md border border-gray-200 bg-white text-gray-700 outline-none focus:border-indigo-300 placeholder:text-gray-300"
        />
      </div>
    </div>
  </template>
</template>
