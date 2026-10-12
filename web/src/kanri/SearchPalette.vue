<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { searchShellItems, type ShellSearchItem } from './shell-search'
import type { Nav } from './shell-nav-map'

const props = defineProps<{ items: ShellSearchItem[]; context: Nav }>()
const emit = defineEmits<{ close: []; navigate: [path: string] }>()
const { t } = useI18n()
const dialog = ref<HTMLDialogElement | null>(null)
const input = ref<HTMLInputElement | null>(null)
const closeButton = ref<HTMLButtonElement | null>(null)
const list = ref<HTMLElement | null>(null)
const listId = useId()
const query = ref('')
const active = ref(0)
const results = computed(() => searchShellItems(props.items, query.value, props.context))
const activeId = computed(() => results.value[active.value] ? `${listId}-${active.value}` : undefined)
watch(results, () => { active.value = 0 })
watch(active, () => list.value?.querySelector<HTMLElement>('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' }), { flush: 'post' })

// A native modal makes the background inert and restores focus on close.
onMounted(() => { dialog.value?.showModal(); input.value?.focus() })
onBeforeUnmount(() => dialog.value?.close())

function _handleKey(event: KeyboardEvent) {
  if (event.isComposing) return
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    event.preventDefault()
    if (results.value.length) active.value = (active.value + (event.key === 'ArrowDown' ? 1 : -1) + results.value.length) % results.value.length
  } else if (event.key === 'Enter') {
    event.preventDefault()
    const item = results.value[active.value]
    if (item) emit('navigate', item.path)
  }
}

function _handleDialogKey(event: KeyboardEvent) {
  // Keep Tab on the two controls instead of cycling through browser chrome.
  if (event.key !== 'Tab') return
  const destination = event.shiftKey && event.target === input.value ? closeButton.value
    : !event.shiftKey && event.target === closeButton.value ? input.value : null
  if (destination) { event.preventDefault(); destination.focus() }
}

function _handleBackdrop(event: MouseEvent) {
  if (event.target !== dialog.value || !dialog.value) return
  const rect = dialog.value.getBoundingClientRect()
  if (event.clientX < rect.left || event.clientX > rect.right || event.clientY < rect.top || event.clientY > rect.bottom) emit('close')
}
</script>

<template>
  <dialog ref="dialog" class="kanri-launcher" :aria-label="t('kanri.shell.hybridShell.jumpLabel')" @cancel.prevent="emit('close')" @click="_handleBackdrop" @keydown="_handleDialogKey">
    <div class="kanri-launcher-input">
      <span class="i-carbon-search" aria-hidden="true"></span>
      <input
        ref="input" v-model="query" autofocus role="combobox" aria-autocomplete="list" aria-expanded="true"
        :aria-controls="listId" :aria-activedescendant="activeId"
        :aria-label="t('kanri.shell.hybridShell.launcherPlaceholder')"
        :placeholder="t('kanri.shell.hybridShell.launcherPlaceholder')"
        data-testid="kanri-launcher-input" @keydown="_handleKey"
      />
      <button ref="closeButton" class="kanri-launcher-close" :aria-label="t('common.close')" @click="emit('close')"><span class="i-carbon-close" aria-hidden="true"></span></button>
    </div>
    <div :id="listId" ref="list" class="kanri-launcher-list" role="listbox" tabindex="-1" :aria-label="t('kanri.shell.hybridShell.launcherResults')">
      <div
        v-for="(item, index) in results" :id="`${listId}-${index}`" :key="item.id"
        class="kanri-launcher-row" role="option" :aria-selected="index === active" :data-kind="item.kind"
        @mousedown.prevent @click="emit('navigate', item.path)" @mousemove="active = index"
      >
        <span class="kanri-launcher-glyph" :class="item.kind === 'setting' ? 'i-carbon-settings' : item.kind === 'space' ? 'i-carbon-categories' : 'i-carbon-document'" aria-hidden="true"></span>
        <span class="kanri-launcher-copy">
          <span class="kanri-launcher-label">{{ item.label }}</span>
          <span class="kanri-launcher-hint">{{ item.location }}</span>
        </span>
        <span class="kanri-launcher-kind">{{ t(`kanri.shell.hybridShell.launcherKinds.${item.kind}`) }}</span>
      </div>
      <div v-if="!results.length" class="kanri-launcher-empty" role="status">{{ t('kanri.shell.hybridShell.launcherEmpty', { query }) }}</div>
    </div>
    <div class="kanri-launcher-footer" aria-hidden="true">{{ t('kanri.shell.hybridShell.launcherKeys') }}</div>
  </dialog>
</template>

<style scoped>
.kanri-launcher {
  position: fixed; inset: 0 0 auto; margin: 12vh auto 0; padding: 0;
  width: min(600px, calc(100vw - 24px)); max-height: 80dvh;
  background: var(--admin-surface); color: var(--admin-fg); font: inherit;
  border: 1px solid var(--admin-border); border-radius: 14px;
  box-shadow: 0 30px 80px rgba(13,34,64,.3); overflow: hidden;
}
.kanri-launcher::backdrop { background: rgba(13,34,64,.25); backdrop-filter: blur(3px); }
.kanri-launcher-input { display: flex; align-items: center; gap: 12px; padding: 16px; border-bottom: 1px solid var(--admin-border); }
.kanri-launcher-input input { flex: 1; min-width: 0; border: none; outline: none; background: transparent; font: inherit; font-size: 16px; color: var(--admin-fg); }
.kanri-launcher-input input::placeholder { color: var(--admin-muted); }
.kanri-launcher-close { display: flex; align-items: center; justify-content: center; width: 28px; height: 28px; flex-shrink: 0; border: 0; border-radius: 5px; background: transparent; color: var(--admin-muted); cursor: pointer; }
.kanri-launcher-close:hover { background: var(--admin-accent-soft); }
.kanri-launcher-list { max-height: 52dvh; overflow: auto; padding: 6px; overscroll-behavior: contain; }
.kanri-launcher-row { display: flex; align-items: center; gap: 12px; padding: 10px; border-radius: 7px; cursor: pointer; }
.kanri-launcher-row[aria-selected="true"] { background: var(--admin-accent-soft); outline: 1px solid var(--admin-accent); outline-offset: -1px; }
.kanri-launcher-glyph { width: 18px; height: 18px; flex-shrink: 0; color: var(--admin-accent); }
.kanri-launcher-copy { display: flex; flex-direction: column; gap: 3px; flex: 1; min-width: 0; }
.kanri-launcher-label { font-size: 14px; overflow-wrap: anywhere; }
.kanri-launcher-hint { font-size: 11px; color: var(--admin-muted); overflow-wrap: anywhere; }
.kanri-launcher-kind { flex-shrink: 0; font-size: 10px; color: var(--admin-muted); }
.kanri-launcher-empty { padding: 28px; text-align: center; color: var(--admin-muted); }
.kanri-launcher-footer { padding: 10px 16px; border-top: 1px solid var(--admin-border); font-size: 11px; color: var(--admin-muted); }
@media (max-width: 480px) {
  .kanri-launcher { margin-top: 6vh; }
  .kanri-launcher-input { gap: 8px; padding: 12px; }
  .kanri-launcher-input input { font-size: 14px; }
  .kanri-launcher-row { gap: 8px; }
}
</style>
