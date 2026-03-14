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
import { startRegistration } from '@simplewebauthn/browser'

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
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const credential = await startRegistration({ optionsJSON: (options as any).publicKey })
    await finishPasskeyRegistration(state_id, name, credential)
    // Done — redirect to dashboard
    await router.push('/')
  } catch (e: unknown) {
    const msg = toErrorMessage(e, 'Registration failed')
    if (!msg.toLowerCase().includes('cancel') && !msg.toLowerCase().includes('abort')) {
      passkeyError.value = msg || 'Registration failed'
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
    totpError.value = toErrorMessage(e, 'Failed to start setup')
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
    totpError.value = toErrorMessage(e, 'Invalid code')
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
          <span class="w-3 h-3 rounded-full bg-indigo-500 inline-block"></span>
          Secure your account
        </div>
        <p class="text-sm text-gray-500 mt-1">
          Add a second factor before you start. You can skip, but it's not recommended.
        </p>
      </div>

      <!-- Option 1: Passkey -->
      <div class="bg-white rounded-xl shadow-sm border border-gray-200 p-5 space-y-3">
        <div class="flex items-center gap-3">
          <div class="i-carbon-fingerprint text-2xl text-indigo-500 shrink-0"></div>
          <div>
            <div class="text-sm font-semibold text-gray-800">Set up a passkey</div>
            <div class="text-xs text-gray-500">Use biometrics or a hardware key — no password needed</div>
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
            placeholder="Passkey name (e.g. MacBook Touch ID)"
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
            Register
          </button>
          <button
            type="button"
            class="btn-secondary"
            @click="showPasskeyForm = false; newKeyName = ''"
          >
            Cancel
          </button>
        </form>

        <button
          v-else
          class="btn-primary w-full"
          :disabled="passkeyBusy"
          @click="showPasskeyForm = true"
        >
          Add passkey
        </button>
      </div>

      <!-- Option 2: TOTP -->
      <div class="bg-white rounded-xl shadow-sm border border-gray-200 p-5 space-y-3">
        <div class="flex items-center gap-3">
          <div class="i-carbon-two-factor-authentication text-2xl text-indigo-500 shrink-0"></div>
          <div>
            <div class="text-sm font-semibold text-gray-800">Set up an authenticator app</div>
            <div class="text-xs text-gray-500">Use Google Authenticator, Aegis, or any TOTP app</div>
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
            {{ totpBusy ? 'Generating…' : 'Set up authenticator' }}
          </button>
        </template>

        <!-- Confirm step: show secret + verify form -->
        <template v-else>
          <div class="space-y-2">
            <p class="text-xs text-gray-600">
              Add this account to your authenticator app using the key below,
              then enter the 6-digit code to confirm.
            </p>
            <div class="flex items-center gap-2">
              <code class="flex-1 text-xs font-mono bg-gray-100 rounded px-3 py-2 tracking-widest select-all break-all">
                {{ totpSecret }}
              </code>
              <button
                class="text-xs text-indigo-600 hover:text-indigo-800 shrink-0"
                @click="copySecret"
              >
                Copy
              </button>
            </div>
            <p class="text-xs text-gray-400">
              Or open this link in your authenticator app:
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
              Confirm
            </button>
          </form>

          <button
            class="text-xs text-gray-400 hover:text-gray-600"
            @click="totpSetupStep = 'idle'; totpCode = ''; totpSecret = ''"
          >
            Start over
          </button>
        </template>
      </div>

      <!-- Skip link -->
      <div class="text-center">
        <RouterLink
          to="/"
          class="text-sm text-gray-400 hover:text-gray-600 underline"
        >
          Skip for now (not recommended)
        </RouterLink>
      </div>
    </div>
  </div>
</template>
