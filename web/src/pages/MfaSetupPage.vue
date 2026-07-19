<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { usePasskeyEnrollment } from '@/composables/usePasskeyEnrollment'
import { useTotpEnrollment } from '@/composables/useTotpEnrollment'

const { t } = useI18n()
const router = useRouter()

// --- Passkey section ---
const newKeyName      = ref('')
const showPasskeyForm = ref(false)

const {
  adding: passkeyBusy,
  error: passkeyError,
  addPasskey,
} = usePasskeyEnrollment({
  // Done — redirect to dashboard. Not awaited: the composable's own
  // `finally` (adding.value = false) runs right after this fires, which is
  // harmless here since the component is about to unmount anyway.
  onEnrolled: () => { router.push('/') },
  registrationFailedMessage: t('pages.mfaSetupPage.passkeyRegistrationFailed'),
})

// --- TOTP section ---
const {
  step: totpSetupStep,
  secret: totpSecret,
  uri: totpUri,
  code: totpCode,
  starting: totpStarting,
  confirming: totpConfirming,
  error: totpError,
  start: startTotpSetup,
  confirm: confirmTotp,
  copySecret,
  reset: cancelTotpSetup,
} = useTotpEnrollment({
  onEnrolled: () => { router.push('/') },
  startFailedMessage: t('pages.mfaSetupPage.totpStartFailed'),
  invalidCodeMessage: t('pages.mfaSetupPage.totpInvalidCode'),
})
</script>

<template>
  <div class="min-h-screen bg-[#f4f5f7] flex items-center justify-center p-4">
    <div class="w-full max-w-md space-y-4">
      <!-- Header -->
      <div class="text-center mb-2">
        <div class="inline-flex items-center gap-2 text-2xl font-bold text-[#1a1a2e]">
          <span class="w-3 h-3 rounded-full bg-admin-accent inline-block"></span>
          {{ t('pages.mfaSetupPage.heading') }}
        </div>
        <p class="text-sm text-admin-muted mt-1">
          {{ t('pages.mfaSetupPage.subheading') }}
        </p>
      </div>

      <!-- Option 1: Passkey -->
      <div class="bg-admin-surface rounded-xl shadow-sm border border-admin-border p-5 space-y-3">
        <div class="flex items-center gap-3">
          <div class="i-carbon-fingerprint text-2xl text-admin-accent shrink-0"></div>
          <div>
            <div class="text-sm font-semibold text-admin-fg">{{ t('pages.mfaSetupPage.passkeyTitle') }}</div>
            <div class="text-xs text-admin-muted">{{ t('pages.mfaSetupPage.passkeyDesc') }}</div>
          </div>
        </div>

        <div
          v-if="passkeyError"
          class="text-sm text-red-700 bg-red-50 border border-red-200 rounded-lg px-3 py-2"
        >
          {{ passkeyError }}
        </div>

        <form v-if="showPasskeyForm" class="flex gap-2" @submit.prevent="addPasskey(newKeyName)">
          <input
            v-model="newKeyName"
            type="text"
            :placeholder="t('pages.mfaSetupPage.passkeyNamePlaceholder')"
            maxlength="64"
            required
            class="input-base flex-1"
            :disabled="passkeyBusy"
          />
          <button
            type="submit"
            class="btn-primary"
            :disabled="passkeyBusy || !newKeyName.trim()"
          >
            {{ t('pages.mfaSetupPage.register') }}
          </button>
          <button
            type="button"
            class="btn-secondary"
            @click="showPasskeyForm = false; newKeyName = ''"
          >
            {{ t('pages.mfaSetupPage.cancel') }}
          </button>
        </form>

        <button
          v-else
          class="btn-primary w-full"
          :disabled="passkeyBusy"
          @click="showPasskeyForm = true"
        >
          {{ t('pages.mfaSetupPage.addPasskey') }}
        </button>
      </div>

      <!-- Option 2: TOTP -->
      <div class="bg-admin-surface rounded-xl shadow-sm border border-admin-border p-5 space-y-3">
        <div class="flex items-center gap-3">
          <div class="i-carbon-two-factor-authentication text-2xl text-admin-accent shrink-0"></div>
          <div>
            <div class="text-sm font-semibold text-admin-fg">{{ t('pages.mfaSetupPage.totpTitle') }}</div>
            <div class="text-xs text-admin-muted">{{ t('pages.mfaSetupPage.totpDesc') }}</div>
          </div>
        </div>

        <div
          v-if="totpError"
          class="text-sm text-red-700 bg-red-50 border border-red-200 rounded-lg px-3 py-2"
        >
          {{ totpError }}
        </div>

        <!-- Idle: show "Set up" button -->
        <template v-if="totpSetupStep === 'idle'">
          <button
            class="btn-secondary w-full"
            :disabled="totpStarting"
            @click="startTotpSetup"
          >
            {{ totpStarting ? t('pages.mfaSetupPage.generating') : t('pages.mfaSetupPage.setUpAuthenticator') }}
          </button>
        </template>

        <!-- Confirm step: show secret + verify form -->
        <template v-else>
          <div class="space-y-2">
            <p class="text-xs text-admin-muted">
              {{ t('pages.mfaSetupPage.totpConfirmNote') }}
            </p>
            <div class="flex items-center gap-2">
              <code class="flex-1 text-xs font-mono bg-admin-surface rounded px-3 py-2 tracking-widest select-all break-all">
                {{ totpSecret }}
              </code>
              <button
                class="text-xs text-admin-accent hover:text-admin-accent shrink-0"
                @click="copySecret"
              >
                {{ t('pages.mfaSetupPage.copy') }}
              </button>
            </div>
            <p class="text-xs text-admin-muted">
              {{ t('pages.mfaSetupPage.totpOrLink') }}
              <a :href="totpUri" class="underline break-all">{{ totpUri }}</a>
            </p>
          </div>

          <form class="flex gap-2" @submit.prevent="confirmTotp">
            <input
              v-model="totpCode"
              type="text"
              inputmode="numeric"
              autocomplete="one-time-code"
              pattern="[0-9]{6}"
              maxlength="6"
              placeholder="000000"
              required
              class="input-base flex-1 text-center tracking-widest"
              :disabled="totpConfirming"
            />
            <button
              type="submit"
              class="btn-primary"
              :disabled="totpConfirming || totpCode.length !== 6"
            >
              {{ t('pages.mfaSetupPage.confirm') }}
            </button>
          </form>

          <button
            class="text-xs text-admin-muted hover:text-admin-muted"
            @click="cancelTotpSetup"
          >
            {{ t('pages.mfaSetupPage.startOver') }}
          </button>
        </template>
      </div>

    </div>
  </div>
</template>
