<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { getCardStyles, type CardStyleInfo } from '@/api/client'
import EmptyState from '@/components/ui/EmptyState.vue'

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

const DEPTHS = computed(() => [
  { value: 'flat', label: t('componentEditors.cardsConfig.depthFlatLabel') },
  { value: 'subtle', label: t('componentEditors.cardsConfig.depthSubtleLabel') },
  { value: 'elevated', label: t('componentEditors.cardsConfig.depthElevatedLabel') },
])

const BORDERS = computed(() => [
  { value: 'none', label: t('componentEditors.cardsConfig.borderNoneLabel') },
  { value: 'hairline', label: t('componentEditors.cardsConfig.borderHairlineLabel') },
  { value: 'visible', label: t('componentEditors.cardsConfig.borderVisibleLabel') },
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
    <!-- Depth -->
    <label class="text-xs font-medium text-admin-fg block mb-2">{{ t('componentEditors.cardsConfig.depthLabel') }}</label>
    <div class="flex flex-col gap-1.5 mb-4">
      <button
        v-for="d in DEPTHS"
        :key="d.value"
        class="flex flex-col items-start px-3 py-2 rounded-md border transition-colors cursor-pointer text-left"
        :class="(config.depth ?? 'subtle') === d.value
          ? 'bg-admin-accent-soft border-admin-accent text-admin-accent-text'
          : 'bg-admin-surface border-admin-border text-admin-fg hover:border-admin-muted'"
        @click="emit('update', 'depth', d.value)"
      >
        <span class="text-xs font-medium">{{ d.label }}</span>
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
          ? 'bg-admin-accent-soft border-admin-accent text-admin-accent-text'
          : 'bg-admin-surface border-admin-border text-admin-fg hover:border-admin-muted'"
        @click="emit('update', 'borders', b.value)"
      >
        <span class="text-xs font-medium">{{ b.label }}</span>
      </button>
    </div>
  </template>

  <template v-if="activeGroup === 'image'">
    <label class="text-xs font-medium text-admin-fg block mb-2">{{ t('componentEditors.cardsConfig.imageStyleLabel') }}</label>
    <div v-if="imageStyles.length" class="flex flex-col gap-1.5">
      <button
        v-for="s in imageStyles"
        :key="s.key"
        class="flex flex-col items-start px-3 py-2 rounded-md border transition-colors cursor-pointer text-left"
        :class="(config.image_style ?? imageStyles[0]?.key) === s.key
          ? 'bg-admin-accent-soft border-admin-accent text-admin-accent-text'
          : 'bg-admin-surface border-admin-border text-admin-fg hover:border-admin-muted'"
        @click="emit('update', 'image_style', s.key)"
      >
        <span class="text-xs font-medium capitalize">{{ s.key }}</span>
      </button>
    </div>
    <EmptyState v-else compact>{{ t('componentEditors.cardsConfig.noCardStyles') }}</EmptyState>
  </template>
</template>
