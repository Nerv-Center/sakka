<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import AnchoredPanel from '@/components/ui/AnchoredPanel.vue'
import { LIST_ICONS, listIconClass } from './list-icons'

defineProps<{ modelValue: string; disabled?: boolean }>()
const emit = defineEmits<{ 'update:modelValue': [icon: string] }>()
const { t } = useI18n()

function choose(icon: string, close: () => void) {
  emit('update:modelValue', icon)
  close()
}
</script>

<template>
  <AnchoredPanel :label="t('tagLists.editor.listIcon')" icon-only align="start" :disabled="disabled">
    <template #trigger><span :class="listIconClass(modelValue)" aria-hidden="true" /></template>
    <template #default="{ close }">
      <div class="icon-grid p-2">
        <button
          v-for="icon in LIST_ICONS" :key="icon" type="button" class="icon-btn"
          :class="{ 'icon-btn-active': icon === modelValue }"
          :aria-label="t(`tagLists.icons.${icon}`)" :aria-pressed="icon === modelValue"
          @click="choose(icon, close)"
        ><span :class="listIconClass(icon)" aria-hidden="true" /></button>
      </div>
    </template>
  </AnchoredPanel>
</template>

<style scoped>
.icon-grid { display: grid; grid-template-columns: repeat(6, 36px); gap: 2px; }
.icon-grid .icon-btn { width: 36px; height: 36px; }
</style>
