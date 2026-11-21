<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref, useId } from 'vue'

/**
 * `bare` drops the trigger's own border, padding and background, for a trigger whose slot draws it; its visible
 * text then names it, and `label` names only the panel. `align` lines the panel up with the trigger's start or end.
 * `inline` keeps the panel next to its trigger instead of at the end of the page, for a trigger inside a modal
 * dialog: everything outside an open modal dialog ignores the pointer and keyboard.
 */
const props = withDefaults(defineProps<{ label: string; disabled?: boolean; iconOnly?: boolean; bare?: boolean; align?: 'start' | 'end'; inline?: boolean }>(),
  { disabled: false, iconOnly: false, bare: false, align: 'end', inline: false })
const id = useId()
const open = ref(false)
const trigger = ref<HTMLButtonElement | null>(null)
const panel = ref<HTMLElement | null>(null)
const position = ref({ top: '0px', left: '0px' })

function close(restoreFocus = false) {
  open.value = false
  document.removeEventListener('pointerdown', outside)
  document.removeEventListener('focusin', focusOutside)
  window.removeEventListener('resize', dismiss)
  window.removeEventListener('scroll', scroll, true)
  if (restoreFocus) trigger.value?.focus()
}
function outside(event: Event) {
  if (!panel.value?.contains(event.target as Node) && !trigger.value?.contains(event.target as Node)) close()
}
function focusOutside(event: Event) { outside(event) }
function dismiss() { close() }
function scroll(event: Event) {
  if (!panel.value?.contains(event.target as Node)) close()
}
async function toggle() {
  if (open.value) { close(true); return }
  open.value = true
  await nextTick()
  if (!open.value || !trigger.value || !panel.value) return
  const anchor = trigger.value.getBoundingClientRect()
  const popup = panel.value.getBoundingClientRect()
  position.value = {
    left: `${Math.max(8, Math.min(props.align === 'start' ? anchor.left : anchor.right - popup.width, window.innerWidth - popup.width - 8))}px`,
    top: `${Math.max(8, Math.min(anchor.bottom + 6 + popup.height <= window.innerHeight - 8 ? anchor.bottom + 6 : anchor.top - popup.height - 6, window.innerHeight - popup.height - 8))}px`,
  }
  panel.value.querySelector<HTMLElement>('button:not(:disabled), input:not(:disabled)')?.focus()
  document.addEventListener('pointerdown', outside)
  document.addEventListener('focusin', focusOutside)
  window.addEventListener('resize', dismiss)
  window.addEventListener('scroll', scroll, true)
}
function navigate(event: KeyboardEvent) {
  if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); close(true); return }
  if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return
  const items = [...(panel.value?.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled)') ?? [])]
  if (!items.length) return
  event.preventDefault()
  const index = items.indexOf(document.activeElement as HTMLElement)
  const next = event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1
    : (index + (event.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length
  items[next]?.focus()
}
onBeforeUnmount(() => close())
</script>

<template>
  <button ref="trigger" type="button" class="anchored-trigger" :class="{ 'anchored-trigger--icon': iconOnly, 'anchored-trigger--bare': bare }"
    :aria-label="bare ? undefined : label" :title="bare ? label : undefined" :aria-expanded="open" :aria-controls="open ? id : undefined" aria-haspopup="dialog"
    :disabled="disabled" @click="toggle" @keydown.down.prevent="!open && toggle()">
    <slot name="trigger" />
  </button>
  <Teleport to="body" :disabled="inline">
    <div v-if="open" :id="id" ref="panel" role="dialog" :aria-label="label"
      class="anchored-panel" :style="position" @keydown="navigate">
      <slot :close="() => close(true)" />
    </div>
  </Teleport>
</template>

<style scoped>
.anchored-trigger { display: inline-flex; align-items: center; justify-content: center; gap: 6px; min-height: 32px; padding: 4px 10px; border: 1px solid var(--admin-border); border-radius: 6px; background: var(--admin-surface); color: var(--admin-fg); font-size: 12px; cursor: pointer; white-space: nowrap; }
.anchored-trigger--icon { width: 36px; height: 36px; padding: 0; background: transparent; border-color: transparent; }
.anchored-trigger--icon > :deep(span) { width: 16px; height: 16px; }
.anchored-trigger:hover { background: var(--admin-accent-soft); }
.anchored-trigger--bare, .anchored-trigger--bare:hover { min-height: 0; padding: 0; border: 0; border-radius: 999px; background: transparent; }
.anchored-trigger:focus-visible, .anchored-panel :deep(:focus-visible) { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.anchored-trigger:disabled { opacity: .5; cursor: default; }
.anchored-panel { position: fixed; z-index: 1000; min-width: 180px; max-width: calc(100vw - 16px); max-height: calc(100dvh - 16px); overflow-y: auto; padding: 6px; border: 1px solid var(--admin-border); border-radius: 8px; background: var(--admin-surface); color: var(--admin-fg); box-shadow: 0 8px 28px #0003; font-size: 13px; }
.anchored-panel :deep(.panel-option) { display: flex; align-items: center; gap: 9px; min-height: 40px; padding: 8px 10px; width: 100%; border: 0; border-radius: 4px; background: transparent; color: inherit; text-align: left; cursor: pointer; }
.anchored-panel :deep(.panel-option:hover) { background: var(--admin-accent-soft); }
.anchored-panel :deep(.panel-danger) { color: var(--admin-danger); border-top: 1px solid var(--admin-border); border-radius: 0; margin-top: 4px; }
@media (pointer: coarse) { .anchored-panel :deep(.panel-option) { min-height: 44px; } }
@media (max-width: 700px) { .anchored-trigger--bare { min-height: 44px; } }
</style>
