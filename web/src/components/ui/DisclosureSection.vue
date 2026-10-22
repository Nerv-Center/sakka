<script setup lang="ts">
import { useId } from 'vue'

const contentId = useId()
const props = withDefaults(defineProps<{
  /** Header title text */
  title: string
  /** Optional subtitle shown on the right */
  subtitle?: string
  /** Size variant */
  size?: 'sm' | 'md' | 'lg'
  /** Whether the section is expanded */
  open?: boolean
  /** Disable interaction */
  disabled?: boolean
  /** Render without the outer card border (flush mode) */
  flush?: boolean
}>(), {
  size: 'md',
  open: false,
  disabled: false,
  flush: false,
})

const emit = defineEmits<{
  'update:open': [value: boolean]
}>()

function toggle() {
  if (!props.disabled) emit('update:open', !props.open)
}

const triggerPadding = {
  sm: 'px-3 py-2 text-xs gap-1.5',
  md: 'px-4 py-3 text-sm gap-2',
  lg: 'px-5 py-4 text-sm gap-2.5',
}

const bodyPadding = {
  sm: 'px-3 pb-3 pt-2',
  md: 'px-4 pb-4 pt-3',
  lg: 'px-5 pb-5 pt-4',
}

const chevronSize = {
  sm: 'text-xs',
  md: 'text-sm',
  lg: 'text-base',
}
</script>

<template>
  <div
    :class="[
      flush ? '' : 'bg-admin-surface border border-admin-border rounded-lg overflow-hidden',
      disabled && 'opacity-50 pointer-events-none',
    ]"
  >
    <button
      class="w-full flex items-center text-left bg-transparent border-none cursor-pointer transition-colors hover:bg-admin-accent-soft focus:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-admin-accent focus-visible:rounded-md"
      :class="triggerPadding[size]"
      :aria-expanded="open"
      :aria-controls="contentId"
      :disabled="disabled"
      @click="toggle"
    >
      <div
        class="i-carbon-chevron-right text-admin-muted transition-transform duration-150 shrink-0"
        :class="[chevronSize[size], open && 'rotate-90']"
      />
      <!-- Icon slot -->
      <slot name="icon" />
      <span class="font-medium text-admin-fg">{{ title }}</span>
      <!-- Right side: subtitle, badge, or actions -->
      <span class="ml-auto flex items-center gap-2">
        <slot name="header-right">
          <span v-if="subtitle" class="text-xs text-admin-muted">{{ subtitle }}</span>
        </slot>
      </span>
    </button>
    <div
      v-if="open"
      :id="contentId"
      class="border-t border-admin-border"
      :class="bodyPadding[size]"
    >
      <slot />
    </div>
  </div>
</template>
