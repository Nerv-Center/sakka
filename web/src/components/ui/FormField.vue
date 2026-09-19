<script setup lang="ts">
import { useId } from 'vue'

defineProps<{
  label: string
  hint?: string
  hideLabel?: boolean
}>()

// Programmatic label association. Non-breaking for the many existing
// prop-less usages (`<FormField label="X"><input /></FormField>`) — the
// label just gains a `for` pointing at nothing until a consumer opts in via
// the scoped slot (`#default="{ id }"` -> `:id="id"` on its own control).
const id = useId()
</script>

<template>
  <div>
    <label :for="id" :class="hideLabel ? 'sr-only' : 'block text-xs text-admin-muted mb-1'">
      {{ label }}
      <span v-if="$slots.labelSuffix" class="ml-1.5 inline-flex align-middle"><slot name="labelSuffix" /></span>
    </label>
    <slot :id="id" />
    <div v-if="hint" class="text-[10px] text-admin-muted mt-0.5">{{ hint }}</div>
  </div>
</template>
