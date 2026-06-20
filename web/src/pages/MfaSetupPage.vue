<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import { toErrorMessage } from '@/utils/error'
import {
  startPasskeyRegistration,
  finishPasskeyRegistration,
  startTotpSetup,
  confirmTotpSetup,
} from '@/api/client'
import { startRegistration, type PublicKeyCredentialCreationOptionsJSON } from '@simplewebauthn/browser'
import { extractPublicKey } from '@/utils/webauthn'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()

const router = useRouter()

// --- Passkey section ---
const passkeyError    = ref('')
const passkeyBusy     = ref(false)
const newKeyName      = ref('')
const showPasskeyForm = ref(false)

// --- TOTP section ---
const totpError    = ref('')
const totpBusy     = ref(false)
const totpSecret   = ref('')
const totpUri      = ref('')
const totpCode     = ref('')
const totpSetupStep = ref<'idle' | 'confirm'>('idle')

async function onAddPasskey() {
  const name = newKeyName.value.trim()
  if (!name) return
  passkeyError.value = ''
  passkeyBusy.value  = true
  try {
    const { state_id, options } = await startPasskeyRegistration()
    const credential = await startRegistration({ optionsJSON: extractPublicKey(options) as unknown as PublicKeyCredentialCreationOptionsJSON })
    await finishPasskeyRegistration(state_id, name, credential)
    // Done — redirect to dashboard
    await router.push('/')
  } catch (e: unknown) {
    const msg = toErrorMessage(e, t('pages.mfaSetupPage.passkeyRegistrationFailed'))
    if (!msg.toLowerCase().includes('cancel') && !msg.toLowerCase().includes('abort')) {
      passkeyError.value = msg || t('pages.mfaSetupPage.passkeyRegistrationFailed')
    }
  } finally {
    passkeyBusy.value = false
  }
}

async function onStartTotp() {
  totpError.value = ''
  totpBusy.value  = true
  try {
    const { secret, otpauth_uri } = await startTotpSetup()
    totpSecret.value    = secret
    totpUri.value       = otpauth_uri
    totpSetupStep.value = 'confirm'
  } catch (e: unknown) {
    totpError.value = toErrorMessage(e, t('pages.mfaSetupPage.totpStartFailed'))
  } finally {
    totpBusy.value = false
  }
}

async function onConfirmTotp() {
  totpError.value = ''
  totpBusy.value  = true
  try {
    await confirmTotpSetup(totpCode.value.trim())
    // Done — redirect to dashboard
    await router.push('/')
  } catch (e: unknown) {
    totpError.value = toErrorMessage(e, t('pages.mfaSetupPage.totpInvalidCode'))
  } finally {
    totpBusy.value = false
  }
}

function copySecret() {
  navigator.clipboard.writeText(totpSecret.value).catch(() => {})
}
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

        <form v-if="showPasskeyForm" class="flex gap-2" @submit.prevent="onAddPasskey">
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
            :disabled="totpBusy"
            @click="onStartTotp"
          >
            {{ totpBusy ? t('pages.mfaSetupPage.generating') : t('pages.mfaSetupPage.setUpAuthenticator') }}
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

          <form class="flex gap-2" @submit.prevent="onConfirmTotp">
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
              :disabled="totpBusy"
            />
            <button
              type="submit"
              class="btn-primary"
              :disabled="totpBusy || totpCode.length !== 6"
            >
              {{ t('pages.mfaSetupPage.confirm') }}
            </button>
          </form>

          <button
            class="text-xs text-admin-muted hover:text-admin-muted"
            @click="totpSetupStep = 'idle'; totpCode = ''; totpSecret = ''"
          >
            {{ t('pages.mfaSetupPage.startOver') }}
          </button>
        </template>
      </div>

    </div>
  </div>
</template>
