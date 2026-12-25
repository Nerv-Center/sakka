<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()

defineProps<{
  groupLabel: string
  colors: { name: string; label: string; value: string }[]
  readOnly?: boolean
}>()

defineEmits<{
  back: []
  change: [name: string, value: string]
  'open-picker': [name: string, event: MouseEvent]
}>()

const backButton = ref<HTMLButtonElement | null>(null)
defineExpose({ focusBack: () => backButton.value?.focus() })
</script>

<template>
  <div>
    <button
      ref="backButton"
      class="text-xs text-admin-accent hover:text-admin-accent mb-2 flex items-center gap-1 bg-transparent border-none cursor-pointer p-0"
      @click="$emit('back')"
    >
      <span aria-hidden="true">&#8249;</span> {{ t('ui.colorScopeDetail.backLabel') }}
    </button>
    <h3 class="text-[10px] font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ groupLabel }}</h3>
    <div class="flex flex-col gap-3">
      <div v-for="color in colors" :key="color.name">
        <div class="flex items-center gap-2 mb-1">
          <button
            type="button"
            :style="{ backgroundColor: color.value }"
            class="w-7 h-7 p-0 rounded-md border border-admin-border cursor-pointer shrink-0"
            :aria-label="t('admin.theme.colorPickerLabel', { label: color.label })"
            :disabled="readOnly"
            @click="$emit('open-picker', color.name, $event)"
          ></button>
          <span class="text-xs font-medium flex-1">{{ color.label }}</span>
        </div>
        <div class="pl-9">
          <input
            v-if="!readOnly"
            type="text"
            :value="color.value"
            :aria-label="color.label"
            class="w-full px-1.5 py-1 text-[11px] font-mono rounded border border-admin-border bg-admin-surface outline-none focus:border-admin-accent"
            @change="$emit('change', color.name, ($event.target as HTMLInputElement).value)"
          />
          <span v-else class="text-[11px] font-mono text-admin-muted">{{ color.value }}</span>
        </div>
      </div>
    </div>
  </div>
</template>
