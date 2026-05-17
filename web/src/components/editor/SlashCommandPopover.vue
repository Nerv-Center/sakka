<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { TYPST_INSERTIONS } from '@/editor/typstInsertions'
import { filterSlashItems } from '@/editor/slashCommandFilter'

const props = defineProps<{ visible: boolean; query: string; top: number; left: number }>()
const emit = defineEmits<{ pick: [id: string]; dismiss: [] }>()
const { t } = useI18n()

const items = computed(() => filterSlashItems(TYPST_INSERTIONS, props.query))
const cursor = ref(0)

watch(() => props.query, () => { cursor.value = 0 })

function handleKey(e: KeyboardEvent) {
  if (!props.visible) return
  if (e.key === 'ArrowDown') {
    cursor.value = Math.min(cursor.value + 1, items.value.length - 1)
    e.preventDefault()
  } else if (e.key === 'ArrowUp') {
    cursor.value = Math.max(cursor.value - 1, 0)
    e.preventDefault()
  } else if (e.key === 'Enter') {
    const hit = items.value[cursor.value]
    if (hit) emit('pick', hit.id)
    e.preventDefault()
  } else if (e.key === 'Escape') {
    emit('dismiss')
    e.preventDefault()
  }
}
</script>

<template>
  <div
    v-if="visible && items.length > 0"
    tabindex="0"
    class="slash-popover"
    :style="{ top: `${top}px`, left: `${left}px` }"
    role="listbox"
    :aria-label="t('editor.slashPopover.label')"
    @keydown="handleKey"
  >
    <div
      v-for="(item, idx) in items"
      :key="item.id"
      :data-testid="`slash-item-${item.id}`"
      :class="['slash-item', { active: idx === cursor }]"
      role="option"
      :aria-selected="idx === cursor"
      @click="emit('pick', item.id)"
      @mouseenter="cursor = idx"
    >
      <span :class="item.icon"></span>
      <span>{{ t(`editor.toolbar.${item.label}`) }}</span>
    </div>
  </div>
</template>

<style scoped>
.slash-popover {
  position: fixed;
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  border-radius: 6px;
  box-shadow: 0 12px 32px rgba(0, 0, 0, 0.12);
  padding: 4px 0;
  z-index: 100;
  min-width: 220px;
  max-height: 320px;
  overflow-y: auto;
  outline: none;
}
.slash-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 7px 12px;
  font-size: 12px;
  font-family: ui-sans-serif;
  color: var(--admin-fg);
  cursor: pointer;
}
.slash-item.active { background: var(--admin-accent); color: var(--admin-accent-fg); }
.slash-item.active span { color: var(--admin-accent-fg); }
</style>
