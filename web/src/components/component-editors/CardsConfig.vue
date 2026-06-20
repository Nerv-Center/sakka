<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { getCardStyles, type CardStyleInfo } from '@/api/client'

const { t } = useI18n()

const props = defineProps<{
  config: Record<string, string>
  activeGroup: string
  /** Theme slug — used to load the catalog-driven image_style options. */
  theme?: string
}>()

const emit = defineEmits<{
  (e: 'update', key: string, value: string): void
}>()

const SHAPES = computed(() => [
  { value: 'sharp', label: t('componentEditors.cardsConfig.shapeSharpLabel'), desc: t('componentEditors.cardsConfig.shapeSharpDesc') },
  { value: 'soft', label: t('componentEditors.cardsConfig.shapeSoftLabel'), desc: t('componentEditors.cardsConfig.shapeSoftDesc') },
  { value: 'rounded', label: t('componentEditors.cardsConfig.shapeRoundedLabel'), desc: t('componentEditors.cardsConfig.shapeRoundedDesc') },
])

const DEPTHS = computed(() => [
  { value: 'flat', label: t('componentEditors.cardsConfig.depthFlatLabel'), desc: t('componentEditors.cardsConfig.depthFlatDesc') },
  { value: 'subtle', label: t('componentEditors.cardsConfig.depthSubtleLabel'), desc: t('componentEditors.cardsConfig.depthSubtleDesc') },
  { value: 'elevated', label: t('componentEditors.cardsConfig.depthElevatedLabel'), desc: t('componentEditors.cardsConfig.depthElevatedDesc') },
])

const BORDERS = computed(() => [
  { value: 'none', label: t('componentEditors.cardsConfig.borderNoneLabel'), desc: t('componentEditors.cardsConfig.borderNoneDesc') },
  { value: 'hairline', label: t('componentEditors.cardsConfig.borderHairlineLabel'), desc: t('componentEditors.cardsConfig.borderHairlineDesc') },
  { value: 'visible', label: t('componentEditors.cardsConfig.borderVisibleLabel'), desc: t('componentEditors.cardsConfig.borderVisibleDesc') },
])

const imageStyles = ref<CardStyleInfo[]>([])

async function loadStyles() {
  if (!props.theme) {
    imageStyles.value = []
    return
  }
  try {
    imageStyles.value = await getCardStyles(props.theme)
  } catch {
    imageStyles.value = []
  }
}

watch(() => props.theme, loadStyles, { immediate: true })
</script>

<template>
  <template v-if="activeGroup === 'style'">
    <!-- Shape -->
    <label class="text-xs font-medium text-admin-fg block mb-2">{{ t('componentEditors.cardsConfig.shapeLabel') }}</label>
    <div class="flex flex-col gap-1.5 mb-4">
      <button
        v-for="s in SHAPES"
        :key="s.value"
        class="flex flex-col items-start px-3 py-2 rounded-md border transition-colors cursor-pointer text-left"
        :class="(config.shape ?? 'soft') === s.value
          ? 'bg-admin-accent-soft border-admin-accent text-admin-accent'
          : 'bg-admin-surface border-admin-border text-admin-fg hover:border-admin-muted'"
        @click="emit('update', 'shape', s.value)"
      >
        <span class="text-xs font-medium">{{ s.label }}</span>
        <span class="text-[10px] opacity-70">{{ s.desc }}</span>
      </button>
    </div>

    <!-- Depth -->
    <label class="text-xs font-medium text-admin-fg block mb-2">{{ t('componentEditors.cardsConfig.depthLabel') }}</label>
    <div class="flex flex-col gap-1.5 mb-4">
      <button
        v-for="d in DEPTHS"
        :key="d.value"
        class="flex flex-col items-start px-3 py-2 rounded-md border transition-colors cursor-pointer text-left"
        :class="(config.depth ?? 'subtle') === d.value
          ? 'bg-admin-accent-soft border-admin-accent text-admin-accent'
          : 'bg-admin-surface border-admin-border text-admin-fg hover:border-admin-muted'"
        @click="emit('update', 'depth', d.value)"
      >
        <span class="text-xs font-medium">{{ d.label }}</span>
        <span class="text-[10px] opacity-70">{{ d.desc }}</span>
      </button>
    </div>

    <!-- Borders -->
    <label class="text-xs font-medium text-admin-fg block mb-2">{{ t('componentEditors.cardsConfig.bordersLabel') }}</label>
    <div class="flex flex-col gap-1.5">
      <button
        v-for="b in BORDERS"
        :key="b.value"
        class="flex flex-col items-start px-3 py-2 rounded-md border transition-colors cursor-pointer text-left"
        :class="(config.borders ?? 'hairline') === b.value
          ? 'bg-admin-accent-soft border-admin-accent text-admin-accent'
          : 'bg-admin-surface border-admin-border text-admin-fg hover:border-admin-muted'"
        @click="emit('update', 'borders', b.value)"
      >
        <span class="text-xs font-medium">{{ b.label }}</span>
        <span class="text-[10px] opacity-70">{{ b.desc }}</span>
      </button>
    </div>
  </template>

  <template v-if="activeGroup === 'image'">
    <label class="text-xs font-medium text-admin-fg block mb-2">{{ t('componentEditors.cardsConfig.imageStyleLabel') }}</label>
    <p class="text-[10px] text-admin-muted mb-3">{{ t('componentEditors.cardsConfig.imageStyleHint') }}</p>
    <div v-if="imageStyles.length" class="flex flex-col gap-1.5">
      <button
        v-for="s in imageStyles"
        :key="s.key"
        class="flex flex-col items-start px-3 py-2 rounded-md border transition-colors cursor-pointer text-left"
        :class="(config.image_style ?? imageStyles[0]?.key) === s.key
          ? 'bg-admin-accent-soft border-admin-accent text-admin-accent'
          : 'bg-admin-surface border-admin-border text-admin-fg hover:border-admin-muted'"
        @click="emit('update', 'image_style', s.key)"
      >
        <span class="text-xs font-medium capitalize">{{ s.key }}</span>
      </button>
    </div>
    <p v-else class="text-[10px] text-admin-muted">{{ t('componentEditors.cardsConfig.noCardStyles') }}</p>
  </template>
</template>
