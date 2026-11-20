<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from 'vue'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
/**
 * The footer status while the writing view holds input for a parse: nothing for the first 500 ms, which a parse
 * normally takes far less than, then a spinner that turns amber from 3 s. The parser gives up on a request after
 * 10 s; the held input is then dropped and `held` turns false.
 */
const props = defineProps<{ held: boolean }>()
const { t } = usePostPageI18n()
const SHOWN_AFTER_MS = 500, SLOW_AFTER_MS = 3000
const phase = ref<'hidden' | 'waiting' | 'slow'>('hidden')
let timers: ReturnType<typeof setTimeout>[] = []
function stop() { timers.forEach(clearTimeout); timers = [] }
watch(() => props.held, held => {
  stop(); phase.value = 'hidden'
  if (held) timers = [setTimeout(() => { phase.value = 'waiting' }, SHOWN_AFTER_MS), setTimeout(() => { phase.value = 'slow' }, SLOW_AFTER_MS)]
}, { immediate: true })
onBeforeUnmount(stop)
</script>

<template>
  <span v-if="phase !== 'hidden'" class="applying-edits" role="status"><span class="spinner" :class="{ slow: phase === 'slow' }" aria-hidden="true"></span>{{ t('status.applyingEdits') }}</span>
</template>
