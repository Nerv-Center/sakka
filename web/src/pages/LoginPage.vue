<script setup lang="ts">
import { ref, onMounted, onBeforeUnmount, computed, nextTick } from 'vue'
import { useRouter, useRoute } from 'vue-router'
import {
  startPasskeyAuthentication,
  finishPasskeyAuthentication,
  login as loginPassword,
  checkBootstrapStatus,
  registerAdmin,
  getOidcProviders,
  exchangeOidcCode,
  verifyTotp,
  getLoginTheme,
} from '@/api/client'
import { startAuthentication } from '@simplewebauthn/browser'
import { useAuth } from '@/composables/useAuth'
import { toErrorMessage } from '@/utils/error'
import type { OidcProvider } from '@/api/types'
import { createEffect, type EffectInstance, type EffectName } from 'sakka-effects'

const router = useRouter()
const route  = useRoute()
const { user, loadUser } = useAuth()

const username = ref('')
const password = ref('')
const error    = ref('')
const loading  = ref(false)

const setupMode   = ref(false)
const oidcProviders = ref<OidcProvider[]>([])

// TOTP state — set when login returns needs_totp: true
const mfaToken  = ref('')
const totpCode  = ref('')
const isLocalhost = ['localhost', '127.0.0.1', '::1'].includes(window.location.hostname)

// Background effect
let bgEffect: EffectInstance | null = null
const hasEffect = ref(false)
const VALID_EFFECTS = ['topographic', 'camouflage', 'lava', 'prism', 'mondrian', 'grain', 'pappi', 'starfield', 'sky']

onBeforeUnmount(() => { bgEffect?.destroy() })

onMounted(async () => {
  // Load login background effect
  try {
    const theme = await getLoginTheme()
    if (theme && typeof theme.effect === 'string' && VALID_EFFECTS.includes(theme.effect)) {
      hasEffect.value = true
      await nextTick()
      bgEffect = createEffect(theme.effect as EffectName, { canvas: '#login-bg', ...theme } as any)
      bgEffect.start()
    }
  } catch { /* non-critical */ }
  // 1. Redeem an exchange code produced by the OIDC callback handler
  const oidcCode = route.query['oidc_code'] as string | undefined
  if (oidcCode) {
    loading.value = true
    try {
      await exchangeOidcCode(oidcCode)
      await loadUser()
      await router.replace('/')
      return
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'OIDC sign-in failed')
    } finally {
      loading.value = false
    }
  }

  // 2. Surface provider-side errors (e.g. user denied access)
  const oidcError = route.query['oidc_error'] as string | undefined
  if (oidcError) {
    const messages: Record<string, string> = {
      registration_closed: 'Registration is not currently open.',
      token_exchange_failed: 'Could not verify your identity with the provider.',
      userinfo_failed: 'Could not retrieve your profile from the provider.',
      state_expired: 'Sign-in session expired — please try again.',
      invalid_state: 'Invalid sign-in session — please try again.',
      user_error: 'Could not create or find your account.',
    }
    error.value = messages[oidcError] ?? `Sign-in error: ${oidcError}`
  }

  // 3. Bootstrap status + OIDC providers in parallel
  const [bootstrapResult, providersResult] = await Promise.allSettled([
    checkBootstrapStatus(),
    getOidcProviders(),
  ])
  if (bootstrapResult.status === 'fulfilled') {
    setupMode.value = bootstrapResult.value.needs_setup
  }
  if (providersResult.status === 'fulfilled') {
    oidcProviders.value = providersResult.value
  }
})

async function onPasskeyLogin() {
  error.value   = ''
  loading.value = true
  try {
    const { state_id, options } = await startPasskeyAuthentication()
    // webauthn-rs wraps options in { publicKey: ... }; @simplewebauthn/browser v13
    // expects the inner object directly.
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const credential = await startAuthentication({ optionsJSON: (options as any).publicKey })
    await finishPasskeyAuthentication(state_id, credential)
    await loadUser()
    const dest = user.value?.default_bundle
      ? `/${user.value.default_bundle}/${user.value.default_bundle === 'editor' ? 'posts' : 'dashboard'}`
      : '/'
    await router.push(dest)
  } catch (e: unknown) {
    // WebAuthn cancellation is not an error worth reporting.
    const msg = toErrorMessage(e, 'Passkey authentication failed')
    if (!msg.toLowerCase().includes('cancel') && !msg.toLowerCase().includes('abort')) {
      error.value = msg
    }
  } finally {
    loading.value = false
  }
}

async function onPasswordLogin() {
  error.value   = ''
  loading.value = true
  try {
    const resp = await loginPassword(username.value.trim(), password.value)
    if ('needs_totp' in resp && resp.needs_totp) {
      mfaToken.value = resp.mfa_token
      totpCode.value = ''
      return
    }
    await loadUser()
    const dest = user.value?.default_bundle
      ? `/${user.value.default_bundle}/${user.value.default_bundle === 'editor' ? 'posts' : 'dashboard'}`
      : '/'
    await router.push(dest)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Login failed')
  } finally {
    loading.value = false
  }
}

async function onTotpVerify() {
  error.value   = ''
  loading.value = true
  try {
    await verifyTotp(mfaToken.value, totpCode.value.trim())
    await loadUser()
    const dest = user.value?.default_bundle
      ? `/${user.value.default_bundle}/${user.value.default_bundle === 'editor' ? 'posts' : 'dashboard'}`
      : '/'
    await router.push(dest)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Authentication failed')
  } finally {
    loading.value = false
  }
}

async function onSetup() {
  error.value   = ''
  loading.value = true
  try {
    await registerAdmin(username.value.trim(), password.value)
    await loadUser()
    // Redirect to MFA setup so the admin can secure their account before
    // accessing the panel. Skipping is allowed from that page.
    await router.push('/setup-mfa')
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Setup failed')
  } finally {
    loading.value = false
  }
}

const subtitle = computed(() => {
  if (setupMode.value) return 'First-time setup'
  return 'Sign in to continue'
})
</script>

<template>
  <div class="min-h-screen flex items-center justify-center p-4" :class="hasEffect ? 'bg-[#0a0a0a]' : 'bg-[#f4f5f7]'">
    <canvas v-if="hasEffect" id="login-bg" class="fixed inset-0 w-full h-full z-0" />
    <div class="w-full max-w-sm" :class="hasEffect ? 'relative z-10' : ''"
    >
      <!-- Logo / brand -->
      <div class="text-center mb-8">
        <div class="inline-flex items-center gap-2 text-2xl font-bold text-[#1a1a2e]">
          <span class="w-3 h-3 rounded-full bg-indigo-500 inline-block"></span>
          Sakka
        </div>
        <p class="text-sm text-gray-500 mt-1">{{ subtitle }}</p>
      </div>

      <!-- ── Setup mode: not on localhost ── -->
      <div
        v-if="setupMode && !isLocalhost"
        class="bg-white rounded-xl shadow-sm border border-amber-200 p-6 text-center space-y-3"
      >
        <div class="i-carbon-warning text-3xl text-amber-500 mx-auto"></div>
        <p class="font-medium text-gray-800">Setup required</p>
        <p class="text-sm text-gray-500">
          This Sakka instance has not been set up yet. Complete setup by
          accessing it from the server's localhost, or via an SSH tunnel:
        </p>
        <code class="block text-xs bg-gray-100 rounded px-3 py-2 text-left text-gray-700 select-all">
          ssh -L 4444:localhost:4444 user@your-server
        </code>
        <p class="text-xs text-gray-400">Then open http://localhost:4444/_kanri/</p>
      </div>

      <!-- ── Setup mode: on localhost ── -->
      <div
        v-else-if="setupMode && isLocalhost"
        class="bg-white rounded-xl shadow-sm border border-gray-200 p-6 space-y-4"
      >
        <p class="text-sm text-gray-600">
          Create your admin account to get started.
        </p>

        <!-- Error banner -->
        <div
          v-if="error"
          class="text-sm text-red-700 bg-red-50 border border-red-200 rounded-lg px-3 py-2"
        >
          {{ error }}
        </div>

        <form class="space-y-3" @submit.prevent="onSetup">
          <div>
            <label class="block text-sm font-medium text-gray-700 mb-1" for="setup-username">
              Username
            </label>
            <input
              id="setup-username"
              v-model="username"
              type="text"
              autocomplete="username"
              required
              class="input-base"
              :disabled="loading"
            />
          </div>
          <div>
            <label class="block text-sm font-medium text-gray-700 mb-1" for="setup-password">
              Password
            </label>
            <input
              id="setup-password"
              v-model="password"
              type="password"
              autocomplete="new-password"
              required
              class="input-base"
              :disabled="loading"
            />
          </div>
          <button
            type="submit"
            class="btn-primary w-full"
            :disabled="loading"
          >
            {{ loading ? 'Creating account…' : 'Create admin account' }}
          </button>
        </form>
      </div>

      <!-- ── TOTP step (shown after password login when 2FA is enrolled) ── -->
      <div
        v-else-if="mfaToken"
        class="bg-white rounded-xl shadow-sm border border-gray-200 p-6 space-y-4"
      >
        <p class="text-sm text-gray-600">
          Enter the 6-digit code from your authenticator app.
        </p>

        <div
          v-if="error"
          class="text-sm text-red-700 bg-red-50 border border-red-200 rounded-lg px-3 py-2"
        >
          {{ error }}
        </div>

        <form class="space-y-3" @submit.prevent="onTotpVerify">
          <div>
            <label class="block text-sm font-medium text-gray-700 mb-1" for="totp-code">
              Authenticator code
            </label>
            <input
              id="totp-code"
              v-model="totpCode"
              type="text"
              inputmode="numeric"
              autocomplete="one-time-code"
              pattern="[0-9]{6}"
              maxlength="6"
              required
              class="input-base tracking-widest text-center text-lg"
              :disabled="loading"
            />
          </div>
          <button
            type="submit"
            class="btn-primary w-full"
            :disabled="loading"
          >
            {{ loading ? 'Verifying…' : 'Verify' }}
          </button>
          <button
            type="button"
            class="btn-secondary w-full"
            :disabled="loading"
            @click="mfaToken = ''; error = ''"
          >
            Back to sign in
          </button>
        </form>
      </div>

      <!-- ── Normal login ── -->
      <div
        v-else
        class="bg-white rounded-xl shadow-sm border border-gray-200 p-6 space-y-4"
      >
        <!-- Error banner -->
        <div
          v-if="error"
          class="text-sm text-red-700 bg-red-50 border border-red-200 rounded-lg px-3 py-2"
        >
          {{ error }}
        </div>

        <!-- OIDC provider buttons -->
        <template v-if="oidcProviders.length > 0">
          <div class="space-y-2">
            <a
              v-for="p in oidcProviders"
              :key="p.name"
              :href="`/api/auth/oidc/start/${p.name}`"
              class="w-full flex items-center justify-center gap-2.5 py-2.5 px-4 rounded-lg border border-gray-300 text-gray-700 font-medium text-sm hover:bg-gray-50 transition-colors"
            >
              <div class="i-carbon-login text-lg"></div>
              Sign in with {{ p.display_name }}
            </a>
          </div>

          <div class="flex items-center gap-3">
            <div class="flex-1 h-px bg-gray-200"></div>
            <span class="text-xs text-gray-400">or</span>
            <div class="flex-1 h-px bg-gray-200"></div>
          </div>
        </template>

        <!-- Passkey button -->
        <button
          class="w-full flex items-center justify-center gap-2.5 py-2.5 px-4 rounded-lg border-2 border-indigo-500 text-indigo-600 font-medium text-sm hover:bg-indigo-50 transition-colors disabled:opacity-50"
          :disabled="loading"
          @click="onPasskeyLogin"
        >
          <div class="i-carbon-fingerprint text-xl"></div>
          Sign in with passkey
        </button>

        <!-- Divider -->
        <div class="flex items-center gap-3">
          <div class="flex-1 h-px bg-gray-200"></div>
          <span class="text-xs text-gray-400">or</span>
          <div class="flex-1 h-px bg-gray-200"></div>
        </div>

        <!-- Password form -->
        <form class="space-y-3" @submit.prevent="onPasswordLogin">
          <div>
            <label class="block text-sm font-medium text-gray-700 mb-1" for="username">
              Username
            </label>
            <input
              id="username"
              v-model="username"
              type="text"
              autocomplete="username"
              required
              class="input-base"
              :disabled="loading"
            />
          </div>
          <div>
            <label class="block text-sm font-medium text-gray-700 mb-1" for="password">
              Password
            </label>
            <input
              id="password"
              v-model="password"
              type="password"
              autocomplete="current-password"
              required
              class="input-base"
              :disabled="loading"
            />
          </div>
          <button
            type="submit"
            class="btn-primary w-full"
            :disabled="loading"
          >
            {{ loading ? 'Signing in…' : 'Sign in' }}
          </button>
        </form>
      </div>
    </div>
  </div>
</template>
