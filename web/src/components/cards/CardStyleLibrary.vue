<script setup lang="ts">
/**
 * Style library for the cards component editor — shows a live-preview tile per
 * [cards.*] style in the theme's catalog, with Edit and Duplicate links per tile
 * and a New style affordance. Mounted only when componentName === 'cards'.
 */
import { ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { RouterLink } from 'vue-router'
import { getCardStyles, type CardStyleInfo } from '@/api/client'

const props = defineProps<{
  /** The theme whose card-style catalog to show. */
  theme: string
}>()

const { t } = useI18n()

const styles = ref<CardStyleInfo[]>([])
const loadError = ref('')

async function load() {
  loadError.value = ''
  if (!props.theme) { styles.value = []; return }
  try {
    styles.value = await getCardStyles(props.theme)
  } catch {
    styles.value = []
    loadError.value = t('cards.cardStyleLibrary.loadError')
  }
}
watch(() => props.theme, load, { immediate: true })

function previewSrc(key: string) {
  return `/api/themes/${encodeURIComponent(props.theme)}/card-styles/${encodeURIComponent(key)}/preview`
}
function editRoute(key: string) {
  return `/admin/themes/${props.theme}/cards/${key}`
}
function duplicateRoute(key: string) {
  return `/admin/themes/${props.theme}/cards/new?from=${encodeURIComponent(key)}`
}
const newRoute = `/admin/themes/${props.theme}/cards/new`
</script>

<template>
  <div class="csl">
    <p v-if="loadError" class="csl-error">{{ loadError }}</p>

    <div class="csl-grid">
      <!-- One tile per catalog style -->
      <div
        v-for="s in styles"
        :key="s.key"
        class="csl-tile"
        data-testid="card-lib-tile"
      >
        <RouterLink :to="editRoute(s.key)" class="csl-frame-link">
          <span class="csl-frame">
            <iframe
              class="csl-preview"
              :src="previewSrc(s.key)"
              loading="lazy"
              tabindex="-1"
              scrolling="no"
              sandbox="allow-same-origin"
              :title="t('cards.cardStyleLibrary.previewTitle', { key: s.key })"
            ></iframe>
          </span>
        </RouterLink>

        <div class="csl-footer">
          <RouterLink :to="editRoute(s.key)" class="csl-name">{{ s.key }}</RouterLink>
          <RouterLink :to="duplicateRoute(s.key)" class="csl-dup" :title="t('cards.cardStyleLibrary.duplicate')">
            <span class="i-carbon-copy"></span>
            {{ t('cards.cardStyleLibrary.duplicate') }}
          </RouterLink>
        </div>
      </div>

      <!-- New style tile -->
      <RouterLink
        :to="newRoute"
        class="csl-tile csl-tile--new"
        data-testid="card-lib-new"
      >
        <span class="csl-new-inner">
          <span class="i-carbon-add csl-new-icon"></span>
          <span class="csl-new-label">{{ t('cards.cardStyleLibrary.newStyle') }}</span>
        </span>
      </RouterLink>
    </div>

    <p v-if="!styles.length && !loadError" class="csl-empty">
      {{ t('cards.cardStyleLibrary.empty') }}
    </p>
  </div>
</template>

<style scoped>
.csl { display: flex; flex-direction: column; gap: 0.5rem; }
.csl-error { font-size: 0.75rem; color: #b91c1c; }

.csl-grid {
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  gap: 0.6rem;
}

.csl-tile {
  display: flex;
  flex-direction: column;
  border: 2px solid var(--admin-border);
  border-radius: 0.55rem;
  background: var(--admin-surface);
  overflow: hidden;
  transition: border-color .15s, box-shadow .15s;
  text-decoration: none;
}
.csl-tile:hover { border-color: var(--admin-accent); }

.csl-frame-link { display: block; }
.csl-frame {
  display: block;
  aspect-ratio: 16 / 10;
  background: var(--admin-bg);
  overflow: hidden;
}
.csl-preview {
  width: 100%;
  height: 100%;
  border: 0;
  pointer-events: none;
  display: block;
}

.csl-footer {
  display: flex;
  align-items: center;
  gap: 0.35rem;
  padding: 0.4rem 0.55rem;
  border-top: 1px solid var(--admin-border);
}
.csl-name {
  flex: 1;
  font-size: 0.74rem;
  font-weight: 600;
  color: var(--admin-fg);
  text-decoration: none;
  text-transform: capitalize;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.csl-name:hover { color: var(--admin-accent); }

.csl-dup {
  display: flex;
  align-items: center;
  gap: 0.2rem;
  font-size: 0.66rem;
  color: var(--admin-muted);
  text-decoration: none;
  white-space: nowrap;
  flex-shrink: 0;
}
.csl-dup:hover { color: var(--admin-accent); }

/* New style tile */
.csl-tile--new {
  min-height: 4rem;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--admin-surface);
  border-style: dashed;
  cursor: pointer;
}
.csl-tile--new:hover { border-color: var(--admin-accent); background: var(--admin-accent-soft); }
.csl-new-inner {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.25rem;
}
.csl-new-icon { font-size: 1.25rem; color: var(--admin-accent); }
.csl-new-label { font-size: 0.72rem; font-weight: 600; color: var(--admin-accent); }

.csl-empty { font-size: 0.72rem; color: var(--admin-muted); margin-top: 0.25rem; }
</style>
