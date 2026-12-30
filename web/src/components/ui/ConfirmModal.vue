<script setup lang="ts">
import { ref, type VNode } from 'vue'
import { useI18n } from 'vue-i18n'
import BaseModal from './BaseModal.vue'
import ErrorBanner from './ErrorBanner.vue'

const props = withDefaults(defineProps<{
  title: string
  /** The item the question is about, on its own line first: its name as code, then a plain label. */
  subject?: { name: string; label?: string }
  message?: string
  /** Further sentences, each in its own paragraph after the message. */
  details?: string[]
  confirmLabel?: string
  cancelLabel?: string
  variant?: 'danger' | 'primary'
  loading?: boolean
  dismissible?: boolean
  /** Shown first inside the dialog, above the subject and the message. */
  error?: string
  /** Where the focus goes on closing when the element that opened the modal is gone. */
  fallbackFocus?: () => HTMLElement | null
}>(), {
  variant: 'danger',
  dismissible: true,
})

const emit = defineEmits<{
  confirm: []
  cancel: []
  dismissError: []
}>()

const { t } = useI18n()
const cancelButton = ref<HTMLButtonElement | null>(null)

function keepDialogFocus({ el }: VNode) {
  if (!(el instanceof HTMLElement) || !el.contains(document.activeElement)) return
  const cancel = cancelButton.value
  // The footer may still have the previous loading state during this update.
  if (!props.loading && cancel && !cancel.disabled) cancel.focus()
  else el.closest('dialog')?.focus()
}
</script>

<template>
  <BaseModal :title="title" :dismissible="dismissible" :fallback-focus="fallbackFocus" @close="emit('cancel')">
    <div class="px-5 py-4 text-sm text-admin-muted [overflow-wrap:anywhere]">
      <ErrorBanner
        v-if="error"
        role="alert"
        :message="error"
        @dismiss="emit('dismissError')"
        @vue:before-unmount="keepDialogFocus"
      />
      <div v-if="subject" data-testid="confirm-modal-subject" class="mb-1 flex flex-wrap items-baseline gap-2">
        <code class="min-w-0 px-1.5 py-0.5 rounded border border-solid border-admin-border bg-admin-accent-soft font-mono text-admin-fg [overflow-wrap:anywhere]">{{ subject.name }}</code>
        <span v-if="subject.label">{{ subject.label }}</span>
      </div>
      <template v-if="details?.length">
        <p v-if="message" class="m-0">{{ message }}</p>
        <p v-for="(sentence, i) in details" :key="i" class="m-0 mt-2 first:mt-0">{{ sentence }}</p>
      </template>
      <template v-else>{{ message }}</template>
      <slot name="content" />
    </div>

    <template #footer>
      <button
        ref="cancelButton"
        class="btn-secondary"
        data-testid="confirm-modal-cancel"
        :disabled="loading"
        @click="emit('cancel')"
      >
        {{ cancelLabel || t('ui.confirmModal.cancel') }}
      </button>
      <button
        :class="variant === 'primary' ? 'btn-primary' : 'btn-danger'"
        data-testid="confirm-modal-confirm"
        :disabled="loading"
        @click="emit('confirm')"
      >
        {{ loading ? t('common.loading') : (confirmLabel || t('ui.confirmModal.confirm')) }}
      </button>
    </template>
  </BaseModal>
</template>
