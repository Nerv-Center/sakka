<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import RadioCardGroup from '@/components/ui/RadioCardGroup.vue'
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
  <template v-if="activeGroup === 'corners'">
    <div class="text-xs font-medium text-admin-fg mb-2">{{ t('componentEditors.shapeConfig.cornersLabel') }}</div>
    <RadioCardGroup
      :model-value="config.preset ?? 'soft'"
      :options="options"
      :aria-label="t('componentEditors.shapeConfig.cornersLabel')"
      @update:model-value="emit('update', 'preset', $event)"
    />
  </template>
</template>
