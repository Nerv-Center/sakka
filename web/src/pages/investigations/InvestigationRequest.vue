<script setup lang="ts">
import { useInvestigationI18n } from './i18n'
defineProps<{ pending: boolean; urlError: string; reasonError: string }>()
const url = defineModel<string>('url', { required: true })
const reason = defineModel<string>('reason', { required: true })
defineEmits<{ review: [] }>()
const { t } = useInvestigationI18n()
</script>

<template>
  <section class="inv-card inv-request">
    <form novalidate @submit.prevent="$emit('review')">
      <h2><span class="i-carbon-security" aria-hidden="true" />{{ t('request') }}</h2>
      <div class="inv-field">
        <label for="investigation-url">{{ t('url') }}</label>
        <input id="investigation-url" v-model="url" name="url" type="text" inputmode="url" autocomplete="off" spellcheck="false" :disabled="pending" :aria-invalid="!!urlError" :aria-describedby="urlError ? 'investigation-url-error' : 'investigation-url-hint'" placeholder="/blogs/research-archive/reports/817/">
        <p v-if="urlError" id="investigation-url-error" class="inv-field-error">{{ urlError }}</p>
        <p v-else id="investigation-url-hint" class="inv-muted">{{ t('urlHint') }}</p>
      </div>
      <div class="inv-field">
        <label for="investigation-reason">{{ t('reason') }}</label>
        <textarea id="investigation-reason" v-model="reason" name="reason" rows="4" :disabled="pending" :aria-invalid="!!reasonError" :aria-describedby="reasonError ? 'investigation-reason-error' : 'investigation-reason-hint'" />
        <p v-if="reasonError" id="investigation-reason-error" class="inv-field-error">{{ reasonError }}</p>
        <p v-else id="investigation-reason-hint" class="inv-muted">{{ t('reasonHint') }}</p>
      </div>
      <div class="inv-form-footer"><button type="submit" class="inv-button inv-primary" :disabled="pending">{{ pending ? t('reviewing') : t('review') }}<span class="i-carbon-arrow-right" aria-hidden="true" /></button><span class="inv-muted"><span class="i-carbon-locked" aria-hidden="true" /> {{ t('readOnly') }}</span></div>
    </form>
    <aside class="inv-terms" :aria-label="t('terms')">
      <span class="i-carbon-locked inv-terms-mark" aria-hidden="true" /><h3>{{ t('terms') }}</h3>
      <dl><div><dt>{{ t('content') }}</dt><dd>{{ t('oneItem') }}</dd></div><div><dt>{{ t('duration') }}</dt><dd>{{ t('oneHour') }}</dd></div><div><dt>{{ t('access') }}</dt><dd>{{ t('readOnly') }}</dd></div><div><dt>{{ t('ownerActivity') }}</dt><dd>{{ t('afterEnd') }}</dd></div></dl>
      <p class="inv-muted">{{ t('everyView') }}</p>
    </aside>
  </section>
</template>
