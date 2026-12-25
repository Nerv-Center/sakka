<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'

export interface ColorGroup {
  name: string
  label: string
  colors: { name: string; label: string; value: string }[]
}

const props = defineProps<{
  groups: ColorGroup[]
}>()

defineEmits<{ select: [groupName: string] }>()

const { t } = useI18n()

const root = ref<HTMLElement | null>(null)
/** Move the focus to a group's button. */
function focusGroup(name: string) {
  const index = props.groups.findIndex(group => group.name === name)
  root.value?.querySelectorAll('button')[index]?.focus()
}
defineExpose({ focusGroup })
</script>

<template>
  <div ref="root" class="flex flex-col gap-2">
    <button
      v-for="group in groups"
      :key="group.name"
      type="button"
      class="color-scope-card"
      @click="$emit('select', group.name)"
    >
      <span class="flex items-center justify-between mb-1.5">
        <span class="text-xs font-semibold">{{ group.label }}</span>
        <span class="text-[10px] text-admin-muted">{{ group.colors.length !== 1 ? t('ui.colorScopeOverview.colorCountPlural', { n: group.colors.length }) : t('ui.colorScopeOverview.colorCountSingular') }} <span aria-hidden="true">&#8250;</span></span>
      </span>
      <span class="flex gap-1 flex-wrap" aria-hidden="true">
        <span
          v-for="color in group.colors"
          :key="color.name"
          :style="{ backgroundColor: color.value }"
          class="w-5 h-5 rounded border border-admin-border"
          :title="color.label"
        />
      </span>
    </button>
  </div>
</template>

<style scoped>
.color-scope-card {
  display: block;
  width: 100%;
  text-align: left;
  font: inherit;
  color: inherit;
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
.color-scope-card:focus-visible {
  outline: 2px solid var(--admin-accent);
  outline-offset: 2px;
}
</style>
