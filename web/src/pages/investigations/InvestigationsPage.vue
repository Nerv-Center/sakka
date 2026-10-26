<script setup lang="ts">
import { nextTick, onUnmounted, ref } from 'vue'
import * as api from '@/api/investigations'
import InvestigationRequest from './InvestigationRequest.vue'
import InvestigationConfirmation from './InvestigationConfirmation.vue'
import InvestigationContent from './InvestigationContent.vue'
import InvestigationHistory from './InvestigationHistory.vue'
import { useInvestigation } from './useInvestigation'
import { useInvestigationI18n } from './i18n'
import './investigations.css'
const { t } = useInvestigationI18n()
const access = useInvestigation(t)
const { grant, post, file, loading, ending, error: accessError, remaining, isOpen } = access
const url = ref('')
const reason = ref('')
const pending = ref(false)
const prepared = ref<api.PreparedInvestigation | null>(null)
const urlError = ref('')
const reasonError = ref('')
const error = ref('')
const errorSummary = ref<HTMLElement | null>(null)
const revision = ref(0)
let controller = new AbortController()
let alive = true
async function showError() { await nextTick(); errorSummary.value?.focus() }
async function review() {
  if (pending.value) return
  error.value = ''; urlError.value = ''; reasonError.value = ''
  if (!url.value.trim()) urlError.value = t('urlRequired')
  const length = [...reason.value.trim()].length
  if (length < 20 || length > 1000) reasonError.value = t('reasonRequired')
  if (urlError.value || reasonError.value) { await showError(); return }
  pending.value = true
  try { const result = await api.prepareInvestigation(url.value.trim(), controller.signal); if (alive) prepared.value = result }
  catch (cause) { if (alive) { urlError.value = cause instanceof Error ? cause.message : t('requestFailed'); await showError() } }
  finally { pending.value = false }
}
async function confirm() {
  if (!prepared.value || pending.value) return
  pending.value = true
  const started = performance.now()
  try {
    const created = await api.createInvestigation({ url: prepared.value.canonical_reference, reason: reason.value.trim(), expires_at: prepared.value.expires_at }, controller.signal)
    if (!alive) return
    prepared.value = null
    ++revision.value
    await access.open(created, started)
  } catch {
    if (alive) { prepared.value = null; error.value = t('createFailed'); ++revision.value; await showError() }
  } finally { pending.value = false }
}
async function end() { await access.end(); ++revision.value }
async function endFromHistory(item: api.InvestigationRecord) {
  if (pending.value) return
  pending.value = true; error.value = ''
  try { await api.endInvestigation(item.id, controller.signal); if (alive) ++revision.value }
  catch { if (alive) { error.value = t('endFailed'); await showError() } }
  finally { pending.value = false }
}
function again() { if (grant.value) { url.value = grant.value.canonical_reference; reason.value = grant.value.reason }; access.close() }
function openHistory(item: api.InvestigationRecord) { if (pending.value) return; void access.open(item, performance.now(), true) }
onUnmounted(() => { alive = false; controller.abort() })
</script>
<template>
  <div class="investigations-page">
    <template v-if="!grant">
      <header class="inv-heading"><div><h1>{{ t('title') }}</h1><p class="inv-muted">{{ t('subtitle') }}</p></div><span class="inv-badge">{{ t('readOnly') }}</span></header>
      <div v-if="error || urlError || reasonError" ref="errorSummary" data-error-summary class="inv-alert" role="alert" tabindex="-1"><p>{{ error || t('validation') }}</p><ul v-if="urlError || reasonError"><li v-if="urlError"><a href="#investigation-url" @click.prevent="errorSummary?.parentElement?.querySelector<HTMLInputElement>('#investigation-url')?.focus()">{{ urlError }}</a></li><li v-if="reasonError"><a href="#investigation-reason" @click.prevent="errorSummary?.parentElement?.querySelector<HTMLTextAreaElement>('#investigation-reason')?.focus()">{{ reasonError }}</a></li></ul></div>
      <InvestigationRequest v-model:url="url" v-model:reason="reason" :pending="pending" :url-error="urlError" :reason-error="reasonError" @review="review" />
      <InvestigationHistory :revision="revision" @open="openHistory" @end="endFromHistory" />
    </template>
    <InvestigationContent v-else :grant="grant" :post="post" :file="file" :loading="loading" :ending="ending" :error="accessError" :remaining="remaining" :is-open="isOpen" @end="end" @close="access.close(); ++revision" @again="again" />
    <InvestigationConfirmation v-if="prepared" :prepared="prepared" :reason="reason.trim()" :pending="pending" @cancel="prepared = null" @confirm="confirm" />
  </div>
</template>
