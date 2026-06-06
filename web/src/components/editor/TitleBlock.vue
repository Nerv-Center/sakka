<script setup lang="ts">
import { useEditorState } from '@/composables/useEditorState'

defineProps<{ zone: 'header' | 'panel' }>()

const { title } = useEditorState()
</script>

<template>
  <input
    v-model="title"
    type="text"
    name="title"
    placeholder="Post title"
    class="w-full text-2xl font-bold text-admin-fg border-none outline-none bg-transparent p-0 placeholder-admin-muted"
  >
</template>
