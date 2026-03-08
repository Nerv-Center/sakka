<script setup lang="ts">
import { useEditorState } from '../../composables/useEditorState'

const props = defineProps<{ zone: 'header' | 'panel' }>()

const { summary } = useEditorState()
</script>

<template>
  <template v-if="props.zone === 'header'">
    <input
      v-model="summary"
      type="text"
      name="summary"
      placeholder="Add a summary..."
      class="w-full text-sm text-gray-500 italic border-none outline-none bg-transparent p-0 placeholder-gray-300"
    >
  </template>
  <template v-else>
    <div class="p-3">
      <label class="text-xs font-medium text-gray-500 mb-1.5 block">Summary</label>
      <textarea
        v-model="summary"
        rows="3"
        placeholder="Add a summary..."
        class="w-full text-sm text-gray-700 border border-gray-200 rounded-md p-2 outline-none focus:border-indigo-300 resize-y bg-white"
      ></textarea>
    </div>
  </template>
</template>
