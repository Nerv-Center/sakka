<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()

defineProps<{
  config: Record<string, string>
  activeGroup: string
}>()

const emit = defineEmits<{
  (e: 'update', key: string, value: string): void
}>()

const STYLES = computed(() => [
  { value: 'none',       label: t('componentEditors.figureConfig.styleNoneLabel'),      desc: t('componentEditors.figureConfig.styleNoneDesc') },
  { value: 'shadow',     label: t('componentEditors.figureConfig.styleShadowLabel'),    desc: t('componentEditors.figureConfig.styleShadowDesc') },
  { value: 'polaroid',   label: t('componentEditors.figureConfig.stylePolaroidLabel'),  desc: t('componentEditors.figureConfig.stylePolaroidDesc') },
  { value: 'editorial',  label: t('componentEditors.figureConfig.styleEditorialLabel'), desc: t('componentEditors.figureConfig.styleEditorialDesc') },
  { value: 'vintage',    label: t('componentEditors.figureConfig.styleVintageLabel'),   desc: t('componentEditors.figureConfig.styleVintageDesc') },
])

const ALIGNS = computed(() => [
  { value: 'left',   label: t('componentEditors.figureConfig.alignLeft') },
  { value: 'center', label: t('componentEditors.figureConfig.alignCenter') },
  { value: 'right',  label: t('componentEditors.figureConfig.alignRight') },
])
</script>

<template>
  <template v-if="activeGroup === 'style'">
    <!-- Style picker -->
    <label class="text-xs font-medium text-admin-fg block mb-2">{{ t('componentEditors.figureConfig.figureStyleLabel') }}</label>
    <div class="flex flex-col gap-1.5 mb-4">
      <button
        v-for="s in STYLES"
        :key="s.value"
        class="flex flex-col items-start px-3 py-2 rounded-md border transition-colors cursor-pointer text-left"
        :class="(config.style ?? 'none') === s.value
          ? 'bg-admin-accent-soft border-admin-accent text-admin-accent'
          : 'bg-admin-surface border-admin-border text-admin-fg hover:border-admin-muted'"
        @click="emit('update', 'style', s.value)"
      >
        <span class="text-xs font-medium">{{ s.label }}</span>
        <span class="text-[10px] opacity-70">{{ s.desc }}</span>
      </button>
    </div>

    <!-- Caption alignment -->
    <label class="text-xs font-medium text-admin-fg block mb-1.5">{{ t('componentEditors.figureConfig.captionAlignmentLabel') }}</label>
    <div class="flex rounded-md border border-admin-border overflow-hidden">
      <button
        v-for="a in ALIGNS"
        :key="a.value"
        class="flex-1 px-2 py-1.5 text-xs border-none cursor-pointer transition-colors capitalize"
        :class="(config.caption_align ?? 'center') === a.value
          ? 'bg-admin-accent-soft text-admin-accent font-medium'
          : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'"
        @click="emit('update', 'caption_align', a.value)"
      >{{ a.label }}</button>
    </div>
  </template>
</template>
