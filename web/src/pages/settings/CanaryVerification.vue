<script setup lang="ts">
import { computed, onBeforeUnmount, ref, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { verifyCanary } from '@/api/client'
import type { CanaryVerifyResponse } from '@/api/types'
import { toErrorMessage } from '@/utils/error'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'

const props = defineProps<{ embeddingActive: boolean | null }>()
const { t } = useI18n()
const open = ref(false)
const text = ref('')
const pagePath = ref('')
const checking = ref(false)
const result = ref<CanaryVerifyResponse | null>(null)
const resultPath = ref('')
const error = ref('')
const textId = useId()
const pathId = useId()
let requestVersion = 0

const embeddingCopy = computed(() => {
  if (props.embeddingActive === true) return t('settings.botProtectionSettings.canary.embeddingActive')
  if (props.embeddingActive === false) return t('settings.botProtectionSettings.canary.embeddingOff')
  return t('settings.botProtectionSettings.canary.embeddingUnknown')
})

function invalidateResult() {
  requestVersion += 1
  checking.value = false
  result.value = null
  resultPath.value = ''
  error.value = ''
}

function updateText(event: Event) {
  text.value = (event.target as HTMLTextAreaElement).value
  invalidateResult()
}

function updatePagePath(event: Event) {
  pagePath.value = (event.target as HTMLInputElement).value
  invalidateResult()
}

async function handleVerify() {
  if (!text.value.trim()) return

  const submittedText = text.value
  const submittedPath = pagePath.value.trim()
  const version = ++requestVersion
  checking.value = true
  result.value = null
  resultPath.value = ''
  error.value = ''

  try {
    const response = await verifyCanary({
      text: submittedText,
      ...(submittedPath ? { page_path: submittedPath } : {}),
    })
    if (version !== requestVersion) return
    result.value = response
    resultPath.value = submittedPath
  } catch (cause: unknown) {
    if (version !== requestVersion) return
    error.value = toErrorMessage(cause, t('settings.botProtectionSettings.canary.verifyError'))
  } finally {
    if (version === requestVersion) checking.value = false
  }
}

onBeforeUnmount(() => { requestVersion += 1 })
</script>

<template>
  <DisclosureSection
    v-model:open="open"
    :title="t('settings.botProtectionSettings.canary.title')"
  >
    <div class="space-y-3">
      <p
        class="rounded-md border border-admin-border bg-admin-accent-soft px-3 py-2 text-xs text-admin-muted"
        :data-embedding-active="embeddingActive === null ? 'unknown' : String(embeddingActive)"
      >
        {{ embeddingCopy }}
      </p>
      <p class="text-xs text-admin-muted">
        {{ t('settings.botProtectionSettings.canary.hint') }}
      </p>

      <div>
        <label :for="textId" class="mb-1 block text-xs font-medium text-admin-muted">
          {{ t('settings.botProtectionSettings.canary.textLabel') }}
        </label>
        <textarea
          :id="textId"
          :value="text"
          rows="4"
          :placeholder="t('settings.botProtectionSettings.canary.placeholder')"
          class="input-base w-full resize-y font-mono text-xs"
          @input="updateText"
        ></textarea>
      </div>

      <div class="flex flex-col gap-3 sm:flex-row sm:items-end">
        <div class="min-w-0 flex-1">
          <label :for="pathId" class="mb-1 block text-xs font-medium text-admin-muted">
            {{ t('settings.botProtectionSettings.canary.pagePathLabel') }}
          </label>
          <input
            :id="pathId"
            :value="pagePath"
            type="text"
            :placeholder="t('settings.botProtectionSettings.canary.pagePathPlaceholder')"
            class="input-base w-full text-sm"
            @input="updatePagePath"
          >
        </div>
        <button
          type="button"
          class="btn-primary w-full shrink-0 sm:w-auto"
          data-action="verify-canary"
          :disabled="!text.trim() || checking"
          @click="handleVerify"
        >
          {{ checking ? t('settings.botProtectionSettings.canary.checking') : t('settings.botProtectionSettings.canary.verify') }}
        </button>
      </div>

      <div v-if="checking" role="status" aria-live="polite" class="text-xs text-admin-muted">
        {{ t('settings.botProtectionSettings.canary.checking') }}
      </div>
      <div
        v-else-if="error"
        role="alert"
        class="rounded-md border border-admin-danger bg-admin-surface px-3 py-2 text-sm text-admin-danger"
      >
        {{ error }}
      </div>
      <div
        v-else-if="result"
        role="status"
        aria-live="polite"
        class="rounded-md border border-admin-border bg-admin-surface px-3 py-2 text-sm"
      >
        <template v-if="result.found">
          <div class="font-medium text-admin-fg">
            {{ t('settings.botProtectionSettings.canary.tokenFound') }}
          </div>
          <div v-if="result.fingerprint" class="mt-1 text-xs text-admin-muted">
            {{ t('settings.botProtectionSettings.canary.fingerprint') }}:
            <code class="rounded bg-admin-accent-soft px-1 py-0.5 font-mono">{{ result.fingerprint }}</code>
          </div>
          <div v-if="result.verified === true" class="mt-1 text-xs font-medium text-admin-success">
            {{ t('settings.botProtectionSettings.canary.verified', { path: resultPath }) }}
          </div>
          <div v-else-if="result.verified === false" class="mt-1 text-xs font-medium text-admin-warning">
            {{ t('settings.botProtectionSettings.canary.mismatch') }}
          </div>
          <div v-else class="mt-1 text-xs text-admin-muted">
            {{ t('settings.botProtectionSettings.canary.providePathHint') }}
          </div>
        </template>
        <template v-else>
          <div class="font-medium text-admin-fg">
            {{ t('settings.botProtectionSettings.canary.notFound') }}
          </div>
          <div class="mt-1 text-xs text-admin-muted">
            {{ t('settings.botProtectionSettings.canary.notFoundDesc') }}
          </div>
        </template>
      </div>
    </div>
  </DisclosureSection>
</template>
