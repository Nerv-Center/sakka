<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'

defineOptions({ inheritAttrs: false })
const props = withDefaults(defineProps<{
  label: string
  group: string
  icon: string
  pressed?: boolean
}>(), { pressed: undefined })
const emit = defineEmits<{ click: [event: MouseEvent] }>()
const { t } = useI18n()
const hint = computed(() => t('editor.toolbar.groupAction', { group: props.group, action: props.label }))
const button = ref<HTMLButtonElement | null>(null)
const tooltip = ref<HTMLElement | null>(null)
const visible = ref(false)
const position = ref({ left: '0px', top: '0px' })
const tooltipId = useId()
let timer: ReturnType<typeof setTimeout> | undefined

function cancelTimer() { clearTimeout(timer); timer = undefined }
function hide() { cancelTimer(); visible.value = false }
async function show() {
  cancelTimer()
  if (button.value?.disabled) return
  visible.value = true
  await nextTick()
  if (!visible.value || !button.value || !tooltip.value) return
  const anchor = button.value.getBoundingClientRect()
  const bounds = tooltip.value.getBoundingClientRect()
  const gutter = 8
  const below = anchor.bottom + gutter
  position.value = {
    left: `${Math.max(gutter, Math.min(anchor.left, window.innerWidth - bounds.width - gutter))}px`,
    top: `${Math.max(gutter, below + bounds.height <= window.innerHeight - gutter ? below : anchor.top - bounds.height - gutter)}px`,
  }
}
function pointerEnter(event: PointerEvent) {
  if (event.pointerType === 'touch') return
  cancelTimer()
  timer = setTimeout(show, 300)
}
function pointerLeave() {
  cancelTimer()
  if (document.activeElement !== button.value) timer = setTimeout(hide, 100)
}
function escape(event: KeyboardEvent) {
  if (event.key !== 'Escape') return
  event.preventDefault()
  event.stopPropagation()
  hide()
}
function click(event: MouseEvent) { hide(); emit('click', event) }
function removeListeners() {
  document.removeEventListener('keydown', escape, true)
  window.removeEventListener('resize', hide)
  window.removeEventListener('scroll', hide, true)
}
watch(visible, open => {
  removeListeners()
  if (open) {
    document.addEventListener('keydown', escape, true)
    window.addEventListener('resize', hide)
    window.addEventListener('scroll', hide, true)
  }
})
onBeforeUnmount(() => { cancelTimer(); removeListeners() })
</script>

<template>
  <button
    ref="button"
    v-bind="$attrs"
    type="button"
    class="editor-toolbar-button"
    :aria-label="label"
    :aria-pressed="pressed"
    :aria-describedby="visible ? tooltipId : undefined"
    @pointerenter="pointerEnter"
    @pointerleave="pointerLeave"
    @focus="show"
    @blur="hide"
    @click="click"
  >
    <span :class="icon" class="editor-toolbar-icon" aria-hidden="true"></span>
  </button>
  <Teleport to="body">
    <div
      v-if="visible"
      :id="tooltipId"
      ref="tooltip"
      role="tooltip"
      class="editor-toolbar-tooltip"
      :style="position"
      @pointerenter="cancelTimer"
      @pointerleave="pointerLeave"
    >{{ hint }}</div>
  </Teleport>
</template>

<style scoped>
.editor-toolbar-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
  box-sizing: border-box;
  width: 28px;
  height: 28px;
  padding: 5px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--admin-fg);
  cursor: pointer;
}
.editor-toolbar-button:hover { background: color-mix(in srgb, var(--admin-fg) 9%, var(--admin-surface)); }
.editor-toolbar-button:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 1px; }
.editor-toolbar-button[aria-pressed="true"] { background: var(--admin-accent); color: var(--admin-accent-fg); }
.editor-toolbar-icon { display: block; width: 16px; height: 16px; }
.editor-toolbar-tooltip {
  position: fixed;
  z-index: 100;
  width: max-content;
  max-width: min(280px, calc(100vw - 16px));
  box-sizing: border-box;
  padding: 6px 8px;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  background: var(--admin-surface);
  color: var(--admin-fg);
  font: 12px/1.5 var(--font-ui, system-ui, sans-serif);
  overflow-wrap: anywhere;
}
@media (pointer: coarse) {
  .editor-toolbar-button { width: 44px; height: 44px; }
}
</style>
