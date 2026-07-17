<script setup lang="ts">
// A vertical stack of full-width, card-style radio options — the hand-drawn
// circle + border-highlight treatment BotProtectionSettings.vue pioneered
// for its preset tiers, generalized so any settings surface with a small
// set of mutually-exclusive, describable choices can use it instead of
// hand-rolling the same button markup again.
import Badge from '@/components/ui/Badge.vue'

export interface RadioCardOption {
  value: string
  label: string
  desc?: string
  /** Optional badge label rendered next to the title. */
  badge?: string
  /** Badge variant name (see Badge.vue). Defaults to 'gray'. */
  badgeVariant?: string
}

const props = defineProps<{
  modelValue: string
  options: RadioCardOption[]
  ariaLabel?: string
}>()

const emit = defineEmits<{ 'update:modelValue': [value: string] }>()

function select(value: string) {
  emit('update:modelValue', value)
}

// Left/Up move to the previous option, Right/Down to the next, wrapping at
// both ends — mirrors SegmentedControl's radiogroup/radio role contract.
function onKeydown(event: KeyboardEvent) {
  const delta = event.key === 'ArrowLeft' || event.key === 'ArrowUp' ? -1
    : event.key === 'ArrowRight' || event.key === 'ArrowDown' ? 1
    : 0
  if (delta === 0 || props.options.length === 0) return
  event.preventDefault()
  const currentIndex = Math.max(props.options.findIndex(o => o.value === props.modelValue), 0)
  const len = props.options.length
  const nextIndex = (currentIndex + delta + len) % len
  emit('update:modelValue', props.options[nextIndex]!.value)
}
</script>

<template>
  <div class="space-y-3" role="radiogroup" :aria-label="ariaLabel" @keydown="onKeydown">
    <button
      v-for="opt in options"
      :key="opt.value"
      type="button"
      role="radio"
      :aria-checked="opt.value === modelValue"
      :data-testid="`radio-card-${opt.value}`"
      class="w-full text-left rounded-lg border-2 p-5 transition-all"
      :class="opt.value === modelValue
        ? 'border-admin-accent bg-admin-accent-soft'
        : 'border-admin-border bg-admin-surface hover:border-admin-border'"
      @click="select(opt.value)"
    >
      <div class="flex items-start gap-4">
        <!-- Radio circle -->
        <div
          class="mt-0.5 w-5 h-5 rounded-full border-2 flex items-center justify-center shrink-0"
          :class="opt.value === modelValue ? 'border-admin-accent' : 'border-admin-border'"
        >
          <div
            v-if="opt.value === modelValue"
            class="w-2.5 h-2.5 rounded-full bg-admin-accent"
          />
        </div>

        <!-- Info -->
        <div class="flex-1 min-w-0">
          <div class="flex items-center gap-2">
            <span class="font-semibold text-sm text-admin-fg">{{ opt.label }}</span>
            <Badge v-if="opt.badge" :variant="opt.badgeVariant ?? 'gray'">{{ opt.badge }}</Badge>
          </div>
          <p v-if="opt.desc" class="text-xs text-admin-muted mt-0.5">{{ opt.desc }}</p>
          <slot v-if="opt.value === modelValue" name="detail" :option="opt" />
        </div>
      </div>
    </button>
  </div>
</template>
