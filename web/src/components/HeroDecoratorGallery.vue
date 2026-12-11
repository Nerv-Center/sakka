<script setup lang="ts">
/**
 * Catalog-sourced hero-decorator picker: one live-preview tile per `[hero_decorator.*]`
 * entry the active theme ships (built-ins + authored). Each tile is an iframe of
 * the real sample render, so you pick the decorator by seeing it. The endpoint
 * returns `[key, accepts_image][]` tuples; the gallery only needs the keys.
 */
import { ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { getHeroDecorators } from '@/api/client'
import { usePreviewThemeMode } from '@/composables/usePreviewThemeMode'
import EmptyState from '@/components/ui/EmptyState.vue'

const props = defineProps<{
  /** The hero section's stored hero_decorator (a catalog key). */
  modelValue: string
  /** The theme whose hero-decorator catalog + previews to show. */
  theme: string
}>()
const emit = defineEmits<{ 'update:modelValue': [string] }>()
const { t } = useI18n()

const styles = ref<string[]>([])

async function load() {
  if (!props.theme) { styles.value = []; return }
  try {
    const pairs = await getHeroDecorators(props.theme)
    styles.value = pairs.map((p) => p[0])
  } catch { styles.value = [] }
}
watch(() => props.theme, load, { immediate: true })

function previewSrc(key: string) {
  return `/api/themes/${encodeURIComponent(props.theme)}/hero-decorators/${encodeURIComponent(key)}/preview`
}

// Render the preview tiles in the admin's light/dark mode (server renders light
// by default → white tiles in dark mode without this).
const root = ref<HTMLElement | null>(null)
const { onPreviewLoad } = usePreviewThemeMode(root)
</script>

<template>
  <div ref="root" class="ssg" data-testid="hero-decorator-gallery">
    <div class="ssg-grid">
      <button
        v-for="key in styles"
        :key="key"
        type="button"
        class="ssg-tile"
        :class="{ 'is-selected': key === modelValue }"
        :aria-pressed="key === modelValue"
        :data-style="key"
        @click="emit('update:modelValue', key)"
      >
        <span class="ssg-frame">
          <iframe
            class="ssg-preview"
            :src="previewSrc(key)"
            loading="lazy"
            tabindex="-1"
            scrolling="no"
            sandbox="allow-same-origin"
            :title="t('components.heroDecoratorGallery.previewTitle', { key })"
            @load="onPreviewLoad"
          ></iframe>
        </span>
        <span class="ssg-label">
          <span class="ssg-name">{{ key }}</span>
          <span v-if="key === modelValue" class="ssg-check i-carbon-checkmark"></span>
        </span>
      </button>
    </div>
    <EmptyState v-if="!styles.length" compact>{{ t('components.heroDecoratorGallery.empty') }}</EmptyState>
  </div>
</template>

<style scoped>
.ssg { display: flex; flex-direction: column; gap: 0.5rem; }
.ssg-grid { display: grid; grid-template-columns: repeat(2, 1fr); gap: 0.6rem; }
.ssg-tile {
  display: flex; flex-direction: column; padding: 0; cursor: pointer;
  border: 2px solid var(--admin-border); border-radius: 0.55rem; background: var(--admin-surface);
  overflow: hidden; text-align: left; transition: border-color .15s, box-shadow .15s;
}
.ssg-tile:hover { border-color: var(--admin-accent); }
.ssg-tile.is-selected { border-color: var(--admin-accent); box-shadow: 0 0 0 1px var(--admin-accent); }
.ssg-frame { display: block; aspect-ratio: 16 / 10; background: var(--admin-bg); overflow: hidden; }
.ssg-preview { width: 100%; height: 100%; border: 0; pointer-events: none; display: block; }
.ssg-label {
  display: flex; align-items: center; gap: 0.35rem; padding: 0.4rem 0.55rem;
  font-size: 0.74rem; font-weight: 600; border-top: 1px solid var(--admin-border); color: var(--admin-fg);
}
.ssg-name { text-transform: capitalize; }
.ssg-tile.is-selected .ssg-label { color: var(--admin-accent); }
.ssg-check { margin-left: auto; color: var(--admin-accent); }
</style>
