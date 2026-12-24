<script setup lang="ts">
import { useI18n } from 'vue-i18n'

defineProps<{ message: string }>()
const emit = defineEmits<{ dismiss: [] }>()
const { t } = useI18n()
</script>

<template>
  <div data-testid="editor-error" class="px-6 py-2 bg-admin-danger-soft text-admin-danger-text text-sm border-b border-admin-danger-border flex items-center gap-2 shrink-0">
    {{ message }}
    <button class="ml-auto text-admin-danger-text hover:underline bg-transparent border-none cursor-pointer text-xs" @click="emit('dismiss')">{{ t('pages.editorPage.dismiss') }}</button>
  </div>
</template>
