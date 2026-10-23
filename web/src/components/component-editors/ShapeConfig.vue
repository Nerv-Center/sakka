<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import ChoiceList from './ChoiceList.vue'
import { PRESETS } from './shape'

const { t } = useI18n()

defineProps<{
  config: Record<string, string>
  activeGroup: string
  theme?: string
}>()

const emit = defineEmits<{ (e: 'update', key: string, value: string): void }>()

const options = computed(() => PRESETS.map(value => ({ value, label: t(`componentEditors.shapeConfig.${value}`) })))
</script>

<template>
  <ChoiceList
    v-if="activeGroup === 'corners'"
    :label="t('componentEditors.shapeConfig.cornersLabel')"
    :options="options"
    :selected="config.preset ?? 'soft'"
    @select="emit('update', 'preset', $event)"
  />
</template>
