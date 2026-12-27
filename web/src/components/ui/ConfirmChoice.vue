<script setup lang="ts">
import { useId } from 'vue'

/** A checkbox in a confirmation, with a line that says what confirming does now. */
defineProps<{ label: string; ticked: string; unticked: string }>()
const checked = defineModel<boolean>({ required: true })
const effectId = useId()
</script>

<template>
  <label class="mt-3 flex items-start gap-2.5 text-admin-fg cursor-pointer">
    <input
      v-model="checked"
      type="checkbox"
      class="mt-0.75 h-3.75 w-3.75 shrink-0 accent-admin-accent"
      data-testid="confirm-choice"
      :aria-describedby="effectId"
    >
    <span>{{ label }}</span>
  </label>
  <p :id="effectId" class="m-0 mt-0.5 ml-6.25" aria-live="polite">{{ checked ? ticked : unticked }}</p>
</template>
