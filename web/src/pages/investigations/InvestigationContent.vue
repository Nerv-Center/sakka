<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import type { InvestigationRecord, InvestigationPostContent, InvestigationFile } from '@/api/investigations'
import RecordDetails from './InvestigationRecord.vue'
import { useInvestigationI18n } from './i18n'
import { formatRemaining, formatTime } from './presentation'
const props = defineProps<{ grant: InvestigationRecord; post: InvestigationPostContent | null; file: InvestigationFile | null; loading: boolean; ending: boolean; error: string; remaining: number; isOpen: boolean }>()
defineEmits<{ end: []; close: []; again: [] }>()
const { t, locale } = useInvestigationI18n()
const objectUrl = ref('')
const mediaKind = computed(() => {
  const type = props.file?.contentType.split(';')[0]?.trim().toLowerCase()
  if (type && ['image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/avif'].includes(type)) return 'image'
  if (type && ['audio/mpeg', 'audio/mp4', 'audio/ogg', 'audio/wav', 'audio/webm'].includes(type)) return 'audio'
  if (type && ['video/mp4', 'video/webm', 'video/ogg'].includes(type)) return 'video'
  return ''
})
function release() { if (objectUrl.value) URL.revokeObjectURL(objectUrl.value); objectUrl.value = '' }
watch(() => props.file, (file) => {
  release()
  // A scriptable original is downloadable only as an inert attachment.
  if (file) objectUrl.value = URL.createObjectURL(mediaKind.value ? file.blob : file.blob.slice(0, file.blob.size, 'application/octet-stream'))
}, { immediate: true })
onUnmounted(release)
</script>
<template>
  <button class="inv-button inv-back" @click="$emit('close')"><span class="i-carbon-arrow-left" aria-hidden="true" />{{ t('history') }}</button>
  <header class="inv-heading"><h1>{{ t(grant.reference.kind === 'post' ? 'reportedPost' : 'reportedFile') }}</h1><span class="inv-badge">{{ t('readOnly') }}</span></header>
  <div v-if="grant.status === 'active'" class="inv-access-banner">
    <div><strong>{{ t('remaining') }} {{ formatRemaining(remaining) }}</strong><p>{{ t('expires') }} {{ formatTime(grant.expires_at, locale) }}</p></div>
    <button data-end-access class="inv-button" :disabled="ending" @click="$emit('end')">{{ ending ? t('ending') : t('end') }}</button>
  </div>
  <p v-if="error" class="inv-alert" role="alert">{{ error }}</p>
  <p v-if="loading" role="status" class="inv-card inv-state">{{ t('loading') }}</p>
  <div v-if="isOpen && (post || file)" class="inv-content-layout">
    <article class="inv-card inv-paper" data-private-content>
      <template v-if="post"><h2>{{ post.title }}</h2><p class="inv-muted">{{ post.date }}</p><pre class="inv-post-source">{{ post.body }}</pre></template>
      <template v-else-if="file">
        <img v-if="mediaKind === 'image'" :src="objectUrl" :alt="grant.reference.kind === 'media' ? grant.reference.filename : ''">
        <audio v-else-if="mediaKind === 'audio'" :src="objectUrl" controls preload="metadata" />
        <video v-else-if="mediaKind === 'video'" :src="objectUrl" controls preload="metadata" />
        <p v-else>{{ t('noPreview') }}</p>
        <a class="inv-button" :href="objectUrl" :download="grant.reference.kind === 'media' ? grant.reference.filename : 'original'">{{ t('download') }}</a>
      </template>
    </article>
    <aside class="inv-card inv-record"><h2>{{ t('record') }}</h2><RecordDetails :grant="grant" /></aside>
  </div>
  <section v-else-if="grant.status !== 'active'" class="inv-card inv-closed">
    <span class="i-carbon-locked" aria-hidden="true" /><h2>{{ t(grant.status) }}</h2><p class="inv-muted">{{ t('closedHint') }}</p><RecordDetails :grant="grant" /><button class="inv-button inv-primary" @click="$emit('again')">{{ t('again') }}</button>
  </section>
</template>
