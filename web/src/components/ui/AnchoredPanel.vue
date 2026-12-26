<script setup lang="ts">
import { ref, useId } from 'vue'
import { usePopover } from 'mood-web/vue'

/**
 * `bare` drops the trigger's own border, padding and background, for a trigger whose slot draws it; its visible
 * text then names it, and `label` names only the panel. `align` lines the panel up with the trigger's start or end.
 * The panel stays next to its trigger in the markup, so it also works inside a modal dialog; the browser shows it
 * in the top layer, above any clipping or stacking around it.
 */
const props = withDefaults(defineProps<{ label: string; disabled?: boolean; iconOnly?: boolean; bare?: boolean; align?: 'start' | 'end' }>(),
  { disabled: false, iconOnly: false, bare: false, align: 'end' })
const id = useId()
const trigger = ref<HTMLButtonElement | null>(null)
const panel = ref<HTMLElement | null>(null)
// Counts the opens: the items mount at the first and afresh at each later one, as they did when the panel
// itself mounted on open, so text like "saved 2 minutes ago" is current. They stay after a close while the
// panel fades out.
const opens = ref(0)
const { controller } = usePopover(panel, trigger, () => ({
  placement: props.align === 'start' ? 'bottom-start' : 'bottom-end',
  initialFocus: 'first',
}))

function close() { controller.value?.close() }
function countOpen(event: ToggleEvent) { if (event.newState === 'open') opens.value++ }
function openFromKey() { if (!controller.value?.isOpen) controller.value?.open() }
function navigate(event: KeyboardEvent) {
  // Escape belongs to this panel: the browser closes it, the page around it does not see the key.
  if (event.key === 'Escape') { event.stopPropagation(); return }
  if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return
  const items = [...(panel.value?.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled)') ?? [])]
  if (!items.length) return
  event.preventDefault()
  const index = items.indexOf(document.activeElement as HTMLElement)
  const next = event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1
    : (index + (event.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length
  items[next]?.focus()
}
</script>

<template>
  <button ref="trigger" type="button" class="anchored-trigger" :class="{ 'anchored-trigger--icon': iconOnly, 'anchored-trigger--bare': bare }"
    :aria-label="bare ? undefined : label" :title="bare ? label : undefined" aria-haspopup="dialog"
    :disabled="disabled" @keydown.down.prevent="openFromKey">
    <slot name="trigger" />
  </button>
  <div :id="id" ref="panel" role="dialog" :aria-label="label" class="anchored-panel" @beforetoggle="countOpen" @keydown="navigate">
    <slot v-if="opens" :key="opens" :close="close" />
  </div>
</template>

<style scoped>
.anchored-trigger { display: inline-flex; align-items: center; justify-content: center; gap: 6px; min-height: 32px; padding: 4px 10px; border: 1px solid var(--admin-border); border-radius: 6px; background: var(--admin-surface); color: var(--admin-fg); font-size: 12px; cursor: pointer; white-space: nowrap; }
.anchored-trigger--icon { width: 36px; height: 36px; padding: 0; background: transparent; border-color: transparent; }
.anchored-trigger--icon > :deep(span) { width: 16px; height: 16px; }
.anchored-trigger:hover { background: var(--admin-accent-soft); }
.anchored-trigger--bare, .anchored-trigger--bare:hover { min-height: 0; padding: 0; border: 0; border-radius: 999px; background: transparent; }
.anchored-trigger:focus-visible, .anchored-panel :deep(:focus-visible) { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.anchored-trigger:disabled { opacity: .5; cursor: default; }
.anchored-panel { position: fixed; min-width: 180px; max-width: calc(100vw - 16px); max-height: calc(100dvh - 16px); overflow-y: auto; padding: 6px; border: 1px solid var(--admin-border); border-radius: 8px; background: var(--admin-surface); color: var(--admin-fg); box-shadow: 0 8px 28px #0003; font-size: 13px; }
.anchored-panel :deep(.panel-option) { display: flex; align-items: center; gap: 9px; min-height: 40px; padding: 8px 10px; width: 100%; border: 0; border-radius: 4px; background: transparent; color: inherit; text-align: left; cursor: pointer; }
.anchored-panel :deep(.panel-option:enabled:hover) { background: var(--admin-accent-soft); }
.anchored-panel :deep(.panel-option:disabled) { opacity: .5; cursor: default; }
.anchored-panel :deep(.panel-danger) { color: var(--admin-danger-text); border-top: 1px solid var(--admin-border); border-radius: 0; margin-top: 4px; }
@media (pointer: coarse) { .anchored-panel :deep(.panel-option) { min-height: 44px; } }
@media (max-width: 700px) { .anchored-trigger--bare { min-height: 44px; } }
</style>
