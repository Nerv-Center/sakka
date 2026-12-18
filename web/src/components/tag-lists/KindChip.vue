<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { type KindHue } from '@/utils/kind-colours'
import { checkedKindHue } from '@/components/tag-lists/kind-hue'

/**
 * A kind's name in its colour; `suggested` draws the dashed outline of a tag the app proposes. `removable` adds a
 * remove button inside the chip, which emits `remove`.
 */
const props = defineProps<{ name: string; hue: string; suggested?: boolean; removable?: boolean; removeLabel?: string }>()
const emit = defineEmits<{ remove: [] }>()
const { t } = useI18n()

const hue = computed<KindHue>(() => checkedKindHue(props.hue))
const style = computed(() => ({
  '--kf': `var(--kind-${hue.value}-fill)`,
  '--ki': `var(--kind-${hue.value}-ink)`,
  '--kl': `var(--kind-${hue.value}-line)`,
}))
</script>

<template>
  <span
    class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-xs font-medium"
    :class="suggested ? 'kind-chip-suggested' : 'kind-chip'"
    :style="style"
    :data-hue="hue"
  >
    {{ name }}
    <button
      v-if="removable" type="button" class="chip-remove" :aria-label="removeLabel ?? t('tagLists.kinds.removeChip', { name })"
      @click="emit('remove')"
    ><span class="i-carbon-close" aria-hidden="true" /></button>
  </span>
</template>

<style scoped>
.chip-remove { display: inline-flex; align-items: center; justify-content: center; width: 16px; height: 16px; margin-right: -4px; padding: 0; border: 0; border-radius: 999px; background: transparent; color: inherit; font-size: 10px; cursor: pointer; }
.chip-remove:hover { background: var(--kl); }
</style>
