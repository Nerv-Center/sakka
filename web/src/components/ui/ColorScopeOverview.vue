<script setup lang="ts">
import { useI18n } from 'vue-i18n'

export interface ColorGroup {
  name: string
  label: string
  colors: { name: string; label: string; value: string }[]
}

defineProps<{
  groups: ColorGroup[]
}>()

defineEmits<{ select: [groupName: string] }>()

const { t } = useI18n()
</script>

<template>
  <div class="flex flex-col gap-2">
    <div
      v-for="group in groups"
      :key="group.name"
      class="color-scope-card"
      @click="$emit('select', group.name)"
    >
      <div class="flex items-center justify-between mb-1.5">
        <span class="text-xs font-semibold">{{ group.label }}</span>
        <span class="text-[10px] text-admin-muted">{{ group.colors.length !== 1 ? t('ui.colorScopeOverview.colorCountPlural', { n: group.colors.length }) : t('ui.colorScopeOverview.colorCountSingular') }} &#8250;</span>
      </div>
      <div class="flex gap-1 flex-wrap">
        <div
          v-for="color in group.colors"
          :key="color.name"
          :style="{ backgroundColor: color.value }"
          class="w-5 h-5 rounded border border-admin-border"
          :title="color.label"
        />
      </div>
    </div>
  </div>
</template>

<style scoped>
.color-scope-card {
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  border-radius: 0.5rem;
  padding: 0.625rem;
  cursor: pointer;
  transition: all 0.15s;
}
.color-scope-card:hover {
  border-color: var(--admin-accent);
  background: var(--admin-accent-soft);
}
</style>
