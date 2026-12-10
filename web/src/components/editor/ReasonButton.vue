<script setup lang="ts">
import { ref, watch } from 'vue'
import { useButtonTooltip } from '../../composables/useButtonTooltip'
import ButtonTooltip from './ButtonTooltip.vue'

/**
 * A button that can say why it does nothing. While `reason` is set the button is `aria-disabled`, stays
 * focusable, ignores clicks and shows the reason as a tooltip on hover and keyboard focus. A button that
 * should be off with no reason takes the native `disabled` attribute from its parent instead. The tooltip is
 * teleported to the body, so the button stays a single element and its parent's styles and attributes apply to it.
 */
const props = defineProps<{ reason?: string }>()
const emit = defineEmits<{ click: [event: MouseEvent] }>()
const button = ref<HTMLButtonElement | null>(null)
const tip = useButtonTooltip(button, { when: () => !!props.reason })
watch(() => props.reason, reason => { if (!reason) tip.hide() })
function handleClick(event: MouseEvent) {
  if (props.reason) return
  emit('click', event)
}
</script>

<template>
  <button
    ref="button"
    type="button"
    :aria-disabled="reason ? 'true' : undefined"
    :aria-describedby="tip.describedby.value"
    v-on="tip.events"
    @click="handleClick"
  >
    <slot />
    <ButtonTooltip :id="tip.id" :visible="tip.visible.value" :position="tip.position.value" @pointerenter="tip.cancelTimer" @pointerleave="tip.pointerLeave">{{ reason }}</ButtonTooltip>
  </button>
</template>
