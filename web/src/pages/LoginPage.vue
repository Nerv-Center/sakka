<script setup lang="ts">
import { ref, onMounted, computed } from 'vue'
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
import type { AuthTheme } from '@/api/client'
import { startAuthentication } from '@simplewebauthn/browser'
import { useAuth } from '@/composables/useAuth'
import { bundleLandingPath } from '@/bundles'
import { toErrorMessage } from '@/utils/error'
import type { OidcProvider } from '@/api/types'
import AuthShell from '@/components/auth/AuthShell.vue'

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
const setupToken = ref(readSetupToken())

// Themed-card payload (background effect, card style, design tokens).
const authTheme = ref<AuthTheme | null>(null)

function readSetupToken(): string {
  const value = route.query.setup_token
  if (typeof value === 'string') return value
  const hash = route.hash.startsWith('#') ? route.hash.slice(1) : route.hash
  return new URLSearchParams(hash).get('setup_token') ?? ''
}

function clearSetupTokenFromUrl() {
  if (!setupToken.value) return
  const query = { ...route.query }
  delete query.setup_token
  const hash = route.hash.includes('setup_token=') ? '' : route.hash
  router.replace({ path: route.path, query, hash }).catch(() => {})
}

onMounted(async () => {
  // Load the themed-card payload (effect + card style + tokens).
  try {
    authTheme.value = await getLoginTheme()
  } catch { /* non-critical — falls back to AuthShell defaults */ }
  clearSetupTokenFromUrl()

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
    checkBootstrapStatus(setupToken.value || undefined),
    getOidcProviders(),
  ])
  if (bootstrapResult.status === 'fulfilled') {
    setupMode.value = bootstrapResult.value.needs_setup
    if (!setupMode.value && setupToken.value) {
      error.value = 'Setup token is invalid, expired, or setup is already complete.'
    }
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
      ? bundleLandingPath(user.value.default_bundle)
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
      ? bundleLandingPath(user.value.default_bundle)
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
      ? bundleLandingPath(user.value.default_bundle)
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
    await registerAdmin(username.value.trim(), password.value, setupToken.value || undefined)
    await loadUser()
    // Redirect to MFA setup so the admin can secure their account before
    // accessing the panel.
    await router.push('/setup-mfa')
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Setup failed')
  } finally {
    loading.value = false
  }
}

const subtitle = computed(() => {
  if (setupMode.value) return 'First-time setup'
  if (mfaToken.value) return 'Two-factor authentication'
  return 'Sign in to continue'
})
</script>

<template>
  <AuthShell
    :card-style="authTheme?.cardStyle"
    :tokens="authTheme?.tokens"
    :effect="authTheme?.effect ?? null"
  >
    <div class="logo">S</div>
    <div class="brand">Sakka</div>
    <div class="subtitle">{{ subtitle }}</div>

    <div v-if="error" class="auth-error">{{ error }}</div>

    <!-- ── First-time setup ── -->
    <template v-if="setupMode">
      <p class="note" style="margin-bottom: 1rem">Create your admin account to get started.</p>
      <form @submit.prevent="onSetup">
        <div class="field">
          <label for="setup-username">Username</label>
          <input
            id="setup-username"
            v-model="username"
            type="text"
            autocomplete="username"
            required
            :disabled="loading"
          />
        </div>
        <div class="field">
          <label for="setup-password">Password</label>
          <input
            id="setup-password"
            v-model="password"
            type="password"
            autocomplete="new-password"
            required
            :disabled="loading"
          />
        </div>
        <button type="submit" class="btn btn-primary" :disabled="loading">
          {{ loading ? 'Creating account…' : 'Create admin account' }}
        </button>
      </form>
    </template>

    <!-- ── TOTP step (after password login when 2FA is enrolled) ── -->
    <template v-else-if="mfaToken">
      <p class="note" style="margin-bottom: 1rem">Enter the 6-digit code from your authenticator app.</p>
      <form @submit.prevent="onTotpVerify">
        <div class="field">
          <label for="totp-code">Authenticator code</label>
          <input
            id="totp-code"
            v-model="totpCode"
            type="text"
            inputmode="numeric"
            autocomplete="one-time-code"
            pattern="[0-9]{6}"
            maxlength="6"
            required
            :disabled="loading"
            style="text-align: center; letter-spacing: 0.3em; font-size: 1.1rem"
          />
        </div>
        <button type="submit" class="btn btn-primary" :disabled="loading">
          {{ loading ? 'Verifying…' : 'Verify' }}
        </button>
        <button type="button" class="btn btn-outline" :disabled="loading" @click="mfaToken = ''; error = ''">
          Back to sign in
        </button>
      </form>
    </template>

    <!-- ── Normal login ── -->
    <template v-else>
      <!-- OIDC providers -->
      <template v-if="oidcProviders.length > 0">
        <a
          v-for="p in oidcProviders"
          :key="p.name"
          :href="`/api/auth/oidc/start/${p.name}`"
          class="btn btn-outline"
          style="text-decoration: none"
        >
          <div class="i-carbon-login text-lg" />
          Sign in with {{ p.display_name }}
        </a>
        <div class="divider">or</div>
      </template>

      <!-- Passkey -->
      <button class="btn btn-outline" :disabled="loading" @click="onPasskeyLogin">
        <div class="i-carbon-fingerprint text-xl" />
        Sign in with passkey
      </button>

      <div class="divider">or</div>

      <!-- Password form -->
      <form @submit.prevent="onPasswordLogin">
        <div class="field">
          <label for="username">Username</label>
          <input
            id="username"
            v-model="username"
            type="text"
            autocomplete="username"
            required
            :disabled="loading"
          />
        </div>
        <div class="field">
          <label for="password">Password</label>
          <input
            id="password"
            v-model="password"
            type="password"
            autocomplete="current-password"
            required
            :disabled="loading"
          />
        </div>
        <button type="submit" class="btn btn-primary" :disabled="loading">
          {{ loading ? 'Signing in…' : 'Sign in' }}
        </button>
      </form>
    </template>
  </AuthShell>
</template>
