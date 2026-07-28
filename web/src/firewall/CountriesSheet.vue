<script setup lang="ts">
/**
 * The Countries drill-in sheet (Automated tab, Block categories group) — two
 * independent ISO 3166-1 alpha-2 chip editors: blocked countries and an
 * allow-only whitelist. Purely presentational: AutomatedTab.vue owns the
 * actual PATCH + optimistic revert for both lists (the same instant-apply
 * idiom as every other control on that tab) and this component only
 * validates/dedupes the typed draft and emits the FULL next array on every
 * add/remove, mirroring how ToggleSwitch/NumberStepper emit a value and
 * leave persistence to their parent.
 *
 * `errorMessage` is threaded in (rather than this component rendering
 * AutomatedTab's own error banner in place) so a PATCH failure while this
 * sheet is open is still visible — the sheet's fixed overlay would otherwise
 * hide the page-level fw-action-error banner behind it. AutomatedTab.vue
 * shows the banner in only one of the two places at a time.
 */
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import BaseModal from '@/components/ui/BaseModal.vue'
import Badge from '@/components/ui/Badge.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'

const props = withDefaults(defineProps<{
  blocked: string[]
  allowed: string[]
  blockedPending?: boolean
  allowedPending?: boolean
  errorMessage?: string
}>(), {
  blockedPending: false,
  allowedPending: false,
  errorMessage: '',
})

const emit = defineEmits<{
  'update:blocked': [codes: string[]]
  'update:allowed': [codes: string[]]
  'dismiss-error': []
  close: []
}>()

const { t } = useI18n()

const ISO_ALPHA2 = /^[A-Z]{2}$/

const blockedDraft = ref('')
const blockedError = ref('')

const allowedDraft = ref('')
const allowedError = ref('')

// Clearing the stale error synchronously inside the input handler (rather
// than via a `watch(blockedDraft, ...)`) matters: a watcher's callback is
// deferred to Vue's next scheduler flush, not run inline with the ref
// write. Typing a correction and immediately pressing Enter/comma — a
// realistic fast-typing sequence, not just a test artifact — dispatches
// both the 'input' and 'keydown' events synchronously before that deferred
// watcher ever runs, so it would fire AFTER commitBlockedDraft() already
// set a fresh error, silently wiping the message it just showed.
function onBlockedInput(e: Event) {
  blockedDraft.value = (e.target as HTMLInputElement).value
  blockedError.value = ''
}
function onAllowedInput(e: Event) {
  allowedDraft.value = (e.target as HTMLInputElement).value
  allowedError.value = ''
}

function commitBlockedDraft() {
  const raw = blockedDraft.value.trim().toUpperCase()
  if (!raw) {
    blockedError.value = ''
    return
  }
  if (!ISO_ALPHA2.test(raw)) {
    blockedError.value = t('pages.firewallPage.countriesInvalidCode')
    return // leave the draft as typed so the user can correct it
  }
  blockedError.value = ''
  blockedDraft.value = ''
  if (props.blocked.includes(raw)) return // already present — nothing to add
  emit('update:blocked', [...props.blocked, raw])
}

function commitAllowedDraft() {
  const raw = allowedDraft.value.trim().toUpperCase()
  if (!raw) {
    allowedError.value = ''
    return
  }
  if (!ISO_ALPHA2.test(raw)) {
    allowedError.value = t('pages.firewallPage.countriesInvalidCode')
    return
  }
  allowedError.value = ''
  allowedDraft.value = ''
  if (props.allowed.includes(raw)) return
  emit('update:allowed', [...props.allowed, raw])
}

function onBlockedKeydown(e: KeyboardEvent) {
  if (e.key === 'Enter' || e.key === ',') {
    e.preventDefault()
    commitBlockedDraft()
  }
}
function onAllowedKeydown(e: KeyboardEvent) {
  if (e.key === 'Enter' || e.key === ',') {
    e.preventDefault()
    commitAllowedDraft()
  }
}

function removeBlocked(code: string) {
  emit('update:blocked', props.blocked.filter(c => c !== code))
}
function removeAllowed(code: string) {
  emit('update:allowed', props.allowed.filter(c => c !== code))
}
</script>

<template>
  <BaseModal :title="t('pages.firewallPage.countriesTitle')" width="440px" @close="emit('close')">
    <div data-testid="fw-countries-sheet" class="cs-body">
      <p class="cs-sub">{{ t('pages.firewallPage.countriesSheetSub') }}</p>

      <ErrorBanner
        v-if="errorMessage"
        data-testid="fw-action-error"
        :message="errorMessage"
        @dismiss="emit('dismiss-error')"
      />

      <div class="cf-label">{{ t('pages.firewallPage.countriesBlockedLabel') }}</div>
      <div class="chip-input">
        <Badge
          v-for="code in blocked" :key="code"
          variant="block" data-testid="fw-countries-blocked-chip"
        >
          {{ code }}
          <button
            type="button" class="chip-x"
            :disabled="blockedPending"
            :aria-label="t('pages.firewallPage.countriesRemoveLabel', { code })"
            @click="removeBlocked(code)"
          ><span class="i-carbon-close" /></button>
        </Badge>
        <input
          :value="blockedDraft"
          type="text"
          data-testid="fw-countries-blocked-input"
          :placeholder="t('pages.firewallPage.countriesBlockedPlaceholder')"
          :aria-label="t('pages.firewallPage.countriesBlockedAriaLabel')"
          :disabled="blockedPending"
          class="chip-text-input"
          @input="onBlockedInput"
          @keydown="onBlockedKeydown"
        >
      </div>
      <div v-if="blockedError" class="cf-error" data-testid="fw-countries-blocked-error">{{ blockedError }}</div>
      <div v-else class="cf-hint">{{ t('pages.firewallPage.countriesBlockedHint') }}</div>

      <div class="cf-label">{{ t('pages.firewallPage.countriesAllowedLabel') }}</div>
      <div class="chip-input">
        <Badge
          v-for="code in allowed" :key="code"
          variant="allow" data-testid="fw-countries-allowed-chip"
        >
          {{ code }}
          <button
            type="button" class="chip-x"
            :disabled="allowedPending"
            :aria-label="t('pages.firewallPage.countriesRemoveLabel', { code })"
            @click="removeAllowed(code)"
          ><span class="i-carbon-close" /></button>
        </Badge>
        <input
          :value="allowedDraft"
          type="text"
          data-testid="fw-countries-allowed-input"
          :placeholder="t('pages.firewallPage.countriesAllowedPlaceholder')"
          :aria-label="t('pages.firewallPage.countriesAllowedAriaLabel')"
          :disabled="allowedPending"
          class="chip-text-input"
          @input="onAllowedInput"
          @keydown="onAllowedKeydown"
        >
      </div>
      <div v-if="allowedError" class="cf-error" data-testid="fw-countries-allowed-error">{{ allowedError }}</div>
      <div v-else class="cf-hint">{{ t('pages.firewallPage.countriesAllowedHint') }}</div>
    </div>

    <template #footer>
      <button type="button" class="btn-primary" data-testid="fw-countries-done" @click="emit('close')">
        {{ t('pages.firewallPage.countriesDone') }}
      </button>
    </template>
  </BaseModal>
</template>

<style scoped>
.cs-body {
  padding: 18px 22px 20px;
  display: flex;
  flex-direction: column;
}
.cs-sub {
  font-size: 0.74rem;
  color: var(--admin-muted);
  margin-bottom: 14px;
}
.cf-label {
  font-size: 0.7rem;
  font-weight: 600;
  color: var(--admin-fg);
  margin: 12px 0 5px;
}
.cf-label:first-of-type {
  margin-top: 0;
}
.chip-input {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
  padding: 7px 9px;
  border-radius: 9px;
  background: var(--admin-bg);
  border: 1px solid var(--admin-border);
  min-height: 36px;
  align-items: center;
}
.chip-x {
  display: inline-flex;
  align-items: center;
  background: transparent;
  border: none;
  padding: 0;
  margin-left: 2px;
  cursor: pointer;
  opacity: 0.6;
  color: currentColor;
  font-size: 0.6rem;
}
.chip-x:hover:not(:disabled) {
  opacity: 1;
}
.chip-x:disabled {
  opacity: 0.3;
  cursor: default;
}
.chip-text-input {
  flex: 1;
  min-width: 90px;
  border: none;
  background: transparent;
  outline: none;
  font-size: 0.72rem;
  color: var(--admin-fg);
  font-family: ui-monospace, 'SF Mono', Menlo, monospace;
}
.chip-text-input::placeholder {
  color: var(--admin-muted);
  font-family: inherit;
}
.cf-hint {
  font-size: 0.66rem;
  color: var(--admin-muted);
  margin-top: 4px;
}
.cf-error {
  font-size: 0.66rem;
  color: var(--admin-danger);
  margin-top: 4px;
}
</style>
