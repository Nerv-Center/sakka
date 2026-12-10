<script setup lang="ts">
import { onUnmounted, ref, watch } from 'vue'
import * as api from '@/api/investigations'
import BaseModal from '@/components/ui/BaseModal.vue'
import Reason from './InvestigationReason.vue'
import RecordDetails from './InvestigationRecord.vue'
import { useInvestigationI18n } from './i18n'
import { formatTime, formatEnd } from './presentation'
import EmptyState from '@/components/ui/EmptyState.vue'
const props = withDefaults(defineProps<{ revision?: number; space?: string }>(), { revision: 0 })
defineEmits<{ open: [grant: api.InvestigationRecord]; end: [grant: api.InvestigationRecord] }>()
const { t, locale } = useInvestigationI18n()
const grants = ref<api.InvestigationRecord[]>([])
const record = ref<api.InvestigationRecord | null>(null)
const loading = ref(true)
const error = ref('')
const offset = ref(0)
const limit = 10
let controller: AbortController | undefined
let sequence = 0
async function load() {
  controller?.abort(); controller = new AbortController()
  const seq = ++sequence
  loading.value = true; error.value = ''; grants.value = []
  try {
    const page = { limit, offset: offset.value }
    const result = props.space ? await api.listSpaceInvestigations(props.space, page, controller.signal) : await api.listInvestigations(page, controller.signal)
    if (seq === sequence) grants.value = result.grants
  } catch { if (seq === sequence) error.value = t(props.space ? 'activityFailed' : 'historyFailed') }
  finally { if (seq === sequence) loading.value = false }
}
watch(() => [props.revision, props.space, offset.value], load, { immediate: true })
onUnmounted(() => { ++sequence; controller?.abort() })
</script>
<template>
  <section :class="{ 'inv-history': !space }" :aria-label="t(space ? 'activityTitle' : 'history')">
    <slot name="heading" :refresh="load" :loading="loading"><header class="inv-history-heading"><h2>{{ t('history') }}</h2><button class="inv-button" :disabled="loading" @click="load">{{ t('refresh') }}</button></header></slot>
    <div class="inv-card">
      <p v-if="loading" class="inv-state" role="status">{{ t('loading') }}</p>
      <p v-else-if="error" class="inv-state inv-field-error" role="alert">{{ error }}</p>
      <EmptyState v-else-if="!grants.length" compact>{{ t(space ? 'activityEmpty' : 'historyEmpty') }}</EmptyState>
      <article v-for="item in grants" :key="item.id" class="inv-grant-row">
        <div class="inv-grant-content"><p class="inv-muted">{{ t(item.reference.kind === 'post' ? 'reportedPost' : 'reportedFile') }}</p><p class="inv-reference">{{ item.canonical_reference }}</p><Reason :reason="item.reason" /><p v-if="space" class="inv-muted">{{ t('investigator') }}: {{ item.actor_name }}</p></div>
        <div class="inv-grant-status"><span class="inv-badge" :class="{ 'inv-badge-active': item.status === 'active' }">{{ t(item.status) }}</span><p>{{ t('started') }} {{ formatTime(item.created_at, locale) }}</p><p>{{ t(item.status === 'active' ? 'expires' : 'ended') }} {{ item.status === 'active' ? formatTime(item.expires_at, locale) : formatEnd(item, locale) }}</p></div>
        <div class="inv-grant-actions"><template v-if="!space && item.status === 'active'"><button class="inv-button" @click="$emit('open', item)">{{ t('open') }}</button><button class="inv-button" @click="$emit('end', item)">{{ t('end') }}</button></template><button v-else class="inv-button" @click="record = item">{{ t('record') }}</button><span class="inv-muted">{{ t('views') }}: {{ item.views }}</span></div>
      </article>
      <footer class="inv-history-footer"><span v-if="!space" class="inv-muted">{{ t('everyView') }}</span><div><button class="inv-button" :disabled="loading || offset === 0" @click="offset = Math.max(0, offset - limit)">{{ t('previous') }}</button><button class="inv-button" :disabled="loading || grants.length < limit" @click="offset += limit">{{ t('next') }}</button></div></footer>
    </div>
  </section>
  <BaseModal v-if="record" :title="t('record')" width="600px" @close="record = null"><div class="investigation-dialog"><span class="inv-badge">{{ t(record.status) }}</span><RecordDetails :grant="record" /></div><template #footer><button class="inv-button" @click="record = null">{{ t('close') }}</button></template></BaseModal>
</template>
