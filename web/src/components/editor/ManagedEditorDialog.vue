<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, useId } from 'vue'
/** The `heading` slot replaces the title; it gets `titleId`, the id its own title must carry. */
defineProps<{ title: string; closeLabel: string; wide?: boolean }>()
const emit = defineEmits<{ close: [] }>()
const dialog = ref<HTMLDialogElement>(), titleId = useId()
let returnFocus: HTMLElement | undefined
onMounted(async () => { returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : undefined; dialog.value?.showModal(); await nextTick(); dialog.value?.querySelector<HTMLElement>('input,select,textarea,button')?.focus() })
onBeforeUnmount(() => { dialog.value?.close(); if (returnFocus?.isConnected) returnFocus.focus() })
</script>
<template>
  <dialog ref="dialog" class="managed-dialog" :class="{ wide }" :aria-labelledby="titleId" @cancel.prevent="emit('close')">
    <div class="dialog-heading"><slot name="heading" :title-id="titleId"><h2 :id="titleId">{{ title }}</h2></slot><button type="button" class="close-button" :aria-label="closeLabel" @click="emit('close')"><span class="i-carbon-close" aria-hidden="true"></span></button></div>
    <slot></slot>
  </dialog>
</template>
<style>
.managed-dialog { box-sizing: border-box; width: calc(100% - 32px); max-width: 480px; max-height: calc(100dvh - 40px); margin: auto; overflow: auto; padding: 26px; border: 1px solid var(--admin-control-border); border-radius: 8px; background: var(--admin-surface); color: var(--admin-fg); box-shadow: 0 22px 90px #0004; font: 13px/1.5 ui-sans-serif, system-ui, sans-serif; }
.managed-dialog.wide { max-width: 1000px; }
.managed-dialog::backdrop { background: rgb(7 16 30 / .55); }
.managed-dialog .dialog-heading { display: flex; justify-content: space-between; align-items: center; gap: 12px; margin-bottom: 20px; }
.managed-dialog h2 { margin: 0; font: 600 23px/1.25 var(--admin-font-display); }
/* A switch keeps its own track and knob. */
.managed-dialog button:not(:where([role='switch'])) { min-height: 38px; padding: 7px 15px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; cursor: pointer; }
.managed-dialog button:disabled { opacity: .55; cursor: default; }
.managed-dialog button:focus-visible, .managed-dialog input:focus-visible, .managed-dialog textarea:focus-visible, .managed-dialog select:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.managed-dialog .close-button { display: grid; place-items: center; width: 38px; padding: 0; border: 0; background: transparent; }
.managed-dialog .close-button span { display: block; width: 20px; height: 20px; }
.managed-dialog label { display: block; margin: 14px 0 6px; font-size: 12px; font-weight: 500; }
.managed-dialog input:not([type='checkbox']), .managed-dialog textarea, .managed-dialog select { box-sizing: border-box; width: 100%; max-width: 100%; min-height: 40px; margin-top: 6px; padding: 9px 11px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; }
.managed-dialog .modal-actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; margin-top: 24px; padding-top: 18px; border-top: 1px solid var(--admin-border); }
.managed-dialog .primary { border-color: var(--admin-accent); background: var(--admin-accent); color: var(--admin-accent-fg); }
.managed-dialog .field-error { color: var(--admin-danger); }
.managed-dialog dl { display: grid; gap: 12px; }
.managed-dialog dl > div { display: flex; justify-content: space-between; gap: 16px; }
.managed-dialog dt { color: var(--admin-muted); }
.managed-dialog dd { margin: 0; overflow-wrap: anywhere; }
@media (max-width: 700px) { .managed-dialog { padding: 20px; } .managed-dialog button:not(:where([role='switch'])), .managed-dialog .close-button, .managed-dialog input:not([type='checkbox']), .managed-dialog select { min-height: 44px; } .managed-dialog .close-button { width: 44px; } }
</style>