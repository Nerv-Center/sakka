<script setup lang="ts">
import { ref } from 'vue'
import { useMenuButton } from 'mood-web/vue'

/**
 * The action menu of a table row on mood-web's menu button: a click, Enter, Space or ArrowDown on the trigger opens
 * the menu and focuses the first item, the arrow keys wrap, Escape closes it and returns focus to the trigger, and
 * the panel is a popover placed under the trigger by mood-web. Choosing an item closes the menu and emits `select`
 * with the item's id. All text comes in through props; the component has none of its own.
 */
export interface RowMenuItem { id: string; label: string; icon?: string; danger?: boolean }

defineProps<{ label: string; items: RowMenuItem[] }>()
const emit = defineEmits<{ select: [id: string] }>()

const buttonEl = ref<HTMLButtonElement | null>(null)
const menuEl = ref<HTMLElement | null>(null)
useMenuButton(buttonEl, menuEl, () => ({
  placement: 'bottom-end' as const,
  onSelect(item: HTMLElement) { if (item.dataset.id !== undefined) emit('select', item.dataset.id) },
}))
</script>

<template>
  <span class="row-menu">
    <button ref="buttonEl" type="button" class="icon-btn" :aria-label="label">
      <span class="i-carbon-overflow-menu-horizontal" aria-hidden="true" />
    </button>
    <div ref="menuEl" class="select-dropdown row-menu-panel">
      <button
        v-for="item in items" :key="item.id" type="button" role="menuitem" class="panel-option"
        :class="{ 'panel-danger': item.danger }" :data-id="item.id"
      ><span v-if="item.icon" :class="item.icon" aria-hidden="true" />{{ item.label }}</button>
    </div>
  </span>
</template>

<style scoped>
.row-menu-panel { min-width: 180px; max-width: calc(100vw - 16px); max-height: calc(100dvh - 16px); overflow-y: auto; margin: 0; padding: 6px; font-size: 13px; }
.panel-option { display: flex; align-items: center; gap: 9px; min-height: 40px; padding: 8px 10px; width: 100%; border: 0; border-radius: 4px; background: transparent; color: inherit; font: inherit; text-align: left; cursor: pointer; }
.panel-option:hover { background: var(--admin-accent-soft); }
.panel-option:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.panel-option > span { flex: none; width: 15px; height: 15px; }
.panel-danger { color: var(--admin-danger-text); border-top: 1px solid var(--admin-border); border-radius: 0; margin-top: 4px; }
@media (pointer: coarse) { .panel-option { min-height: 44px; } }
</style>
