<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

const props = defineProps<{
  postId: number | null
  space: string
  category: string
  slug: string
  title: string
  summary: string
  tags: string[]
  publishedAt: string
  wordCount: number
  status: 'draft' | 'scheduled' | 'published'
}>()

const emit = defineEmits<{
  'update:title': [v: string]
  'update:summary': [v: string]
  'update:tags': [v: string[]]
  duplicate: []
  delete: []
}>()

const { t, d, n } = useI18n()

const kickerText = computed(() => {
  const idPart = props.postId != null ? `#${props.postId} · ` : ''
  const space = props.space?.toUpperCase() ?? ''
  const cat = props.category?.toUpperCase() ?? ''
  return `${idPart}${[space, cat].filter(Boolean).join(' / ')}`
})

const formattedDate = computed(() => {
  if (!props.publishedAt) return ''
  try { return d(new Date(props.publishedAt), 'short').toUpperCase() } catch { return props.publishedAt }
})

const formattedWordCount = computed(() => {
  try { return n(props.wordCount) } catch { return String(props.wordCount) }
})

const statusLabel = computed(() => t(`editor.head.status.${props.status}`).toUpperCase())
const statusColor = computed(() => ({
  draft: '#8a8675',
  scheduled: '#d4a64a',
  published: '#5b9d6e',
}[props.status]))
</script>

<template>
  <section class="head" role="banner" aria-label="Post header">
    <div data-testid="head-kicker" class="kicker">{{ kickerText }}</div>

    <h1 data-testid="head-title" class="title">{{ title || t('editor.head.untitled') }}</h1>

    <p data-testid="head-dek" class="dek" :class="{ placeholder: !summary }">
      {{ summary || t('editor.head.addSummary') }}
    </p>

    <div data-testid="head-dateline" class="dateline">
      <span v-if="formattedDate">{{ formattedDate }}</span>
      <span v-if="formattedDate && slug" class="sep">·</span>
      <span v-if="slug" class="slug">{{ slug }}</span>
      <span class="sep">·</span>
      <span>{{ formattedWordCount }} {{ t('editor.head.words') }}</span>
      <span class="sep">·</span>
      <span class="status" :style="{ color: statusColor }">{{ statusLabel }}</span>
    </div>

    <div class="chips" data-testid="head-chips">
      <span v-for="tag in tags" :key="tag" class="chip">{{ tag }}</span>
    </div>
  </section>
</template>

<style scoped>
.head {
  background: #fbfaf6;
  padding: 28px 56px 22px;
  position: relative;
  border-bottom: 1px solid #ece8db;
}
.kicker {
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 10px;
  color: #5b6d8c;
  letter-spacing: 0.16em;
  text-transform: uppercase;
  margin-bottom: 6px;
}
.title {
  font-family: 'Source Serif 4', ui-serif, Georgia, serif;
  font-size: 30px;
  font-weight: 600;
  line-height: 1.12;
  color: #0d2240;
  letter-spacing: -0.012em;
  margin: 0 0 8px;
}
.dek {
  font-family: 'Source Serif 4', ui-serif, Georgia, serif;
  font-style: italic;
  font-size: 15px;
  color: #4d4a3c;
  line-height: 1.5;
  margin: 0 0 14px;
  max-width: 60ch;
}
.dek.placeholder { color: #a8a496; }
.dateline {
  font-family: 'JetBrains Mono', monospace;
  font-size: 10px;
  color: #5b6d8c;
  letter-spacing: 0.08em;
  display: flex;
  gap: 10px;
  flex-wrap: wrap;
  text-transform: uppercase;
}
.dateline .sep { color: #d4c890; }
.dateline .status { font-weight: 600; }
.chips {
  position: absolute;
  right: 32px;
  top: 30px;
  display: flex;
  flex-direction: column;
  gap: 5px;
  align-items: flex-end;
}
.chip {
  background: white;
  border: 1px solid #e5dfce;
  padding: 2px 10px;
  border-radius: 12px;
  font-family: ui-sans-serif, system-ui, sans-serif;
  font-size: 11px;
  color: #1e3d6f;
}
</style>
