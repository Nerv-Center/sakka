<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import { useEditorState } from '@/composables/useEditorState'

defineProps<{ zone: 'header' | 'panel' }>()

const { t } = useI18n()
const { title } = useEditorState()
</script>

<template>
  <input
    v-model="title"
    type="text"
    name="title"
    :placeholder="t('editor.titleBlock.placeholder')"
    class="w-full text-2xl font-bold text-admin-fg border-none outline-none bg-transparent p-0 placeholder-admin-muted"
  >
</template>
