<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import ChoiceList from './ChoiceList.vue'
import { DEPTHS, BORDERS } from './buttons'

const { t } = useI18n()

defineProps<{
  config: Record<string, string>
  activeGroup: string
  theme?: string
}>()

const emit = defineEmits<{ (e: 'update', key: string, value: string): void }>()

const depths = computed(() => DEPTHS.map(value => ({ value, label: t(`componentEditors.buttonsConfig.depth.${value}`) })))
const borders = computed(() => BORDERS.map(value => ({ value, label: t(`componentEditors.buttonsConfig.borders.${value}`) })))
</script>

<template>
  <template v-if="activeGroup === 'style'">
    <ChoiceList
      :label="t('componentEditors.buttonsConfig.depthLabel')"
      :options="depths"
      :selected="config.depth ?? 'subtle'"
      @select="emit('update', 'depth', $event)"
    />
    <ChoiceList
      :label="t('componentEditors.buttonsConfig.bordersLabel')"
      :options="borders"
      :selected="config.borders ?? 'hairline'"
      @select="emit('update', 'borders', $event)"
    />
  </template>
</template>
