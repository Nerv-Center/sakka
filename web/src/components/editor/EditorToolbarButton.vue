<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useButtonTooltip } from '../../composables/useButtonTooltip'
import ButtonTooltip from './ButtonTooltip.vue'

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
const tip = useButtonTooltip(button, { when: () => !button.value?.disabled })
function click(event: MouseEvent) { tip.hide(); emit('click', event) }
</script>

<template>
  <button
    ref="button"
    v-bind="$attrs"
    type="button"
    class="editor-toolbar-button"
    :aria-label="label"
    :aria-pressed="pressed"
    :aria-describedby="tip.describedby.value"
    v-on="tip.events"
    @click="click"
  >
    <span :class="icon" class="editor-toolbar-icon" aria-hidden="true"></span>
  </button>
  <ButtonTooltip :id="tip.id" :visible="tip.visible.value" :position="tip.position.value" @pointerenter="tip.cancelTimer" @pointerleave="tip.pointerLeave">{{ hint }}</ButtonTooltip>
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
@media (pointer: coarse) {
  .editor-toolbar-button { width: 44px; height: 44px; }
}
</style>
