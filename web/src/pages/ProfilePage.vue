<script setup lang="ts">
import { ref, onMounted, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { toErrorMessage } from '@/utils/error'
import {
  listPasskeys,
  startPasskeyRegistration,
  finishPasskeyRegistration,
  deletePasskey,
  getTotpStatus,
  startTotpSetup,
  confirmTotpSetup,
  deleteTotp,
  getUserPreferences,
  updateUserPreferences,
  patchProfilePublicContributions,
  changePassword,
} from '@/api/client'
import { startRegistration, type PublicKeyCredentialCreationOptionsJSON } from '@simplewebauthn/browser'
import { extractPublicKey } from '@/utils/webauthn'
import { useAuth } from '@/composables/useAuth'
import { useConfirmAction } from '@/composables/useConfirmAction'
import type { PasskeyInfo } from '@/api/types'
import ItemRow from '@/components/ui/ItemRow.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'

const { t } = useI18n()
const { user } = useAuth()

// --- Public contributions opt-in ---
// Mirrors `user.public_contributions` from `useAuth()`. The `useAuth`
// payload is loaded once on login, so we seed from it and keep in sync
// in case the cached user ref refreshes later (e.g. on remount).
const publicContributions = ref(user.value?.public_contributions ?? false)
const publicContributionsSaved = ref(false)
let publicContributionsSavedTimer: number | null = null

watch(() => user.value?.public_contributions, (v) => {
  if (typeof v === 'boolean') publicContributions.value = v
})

async function setPublicContributions(v: boolean) {
  // Optimistic update — flip immediately, revert on error.
  publicContributions.value = v
  try {
    await patchProfilePublicContributions(v)
    // Reflect back into the cached user so other views see the change
    // without needing a refetch.
    if (user.value) user.value.public_contributions = v
    publicContributionsSaved.value = true
    if (publicContributionsSavedTimer !== null) {
      window.clearTimeout(publicContributionsSavedTimer)
    }
    publicContributionsSavedTimer = window.setTimeout(() => {
      publicContributionsSaved.value = false
      publicContributionsSavedTimer = null
    }, 2000)
  } catch (e: unknown) {
    publicContributions.value = !v
    console.error('Failed to update public_contributions', toErrorMessage(e))
  }
}

// --- Change password state ---
const pwCurrent     = ref('')
const pwNew         = ref('')
const pwConfirm     = ref('')
const pwSubmitting  = ref(false)
const pwError       = ref('')
const pwSuccess     = ref(false)
let pwSuccessTimer: number | null = null

function validatePassword(): boolean {
  if (pwNew.value.length < 8) {
    pwError.value = t('profile.passwordErrorTooShort')
    return false
  }
  if (pwNew.value !== pwConfirm.value) {
    pwError.value = t('profile.passwordErrorMismatch')
    return false
  }
  return true
}

async function submitPassword() {
  pwError.value = ''
  pwSuccess.value = false
  if (!validatePassword()) return

  pwSubmitting.value = true
  try {
    await changePassword(pwCurrent.value, pwNew.value)
    pwCurrent.value = ''
    pwNew.value = ''
    pwConfirm.value = ''
    pwSuccess.value = true
    if (pwSuccessTimer !== null) window.clearTimeout(pwSuccessTimer)
    pwSuccessTimer = window.setTimeout(() => {
      pwSuccess.value = false
      pwSuccessTimer = null
    }, 4000)
  } catch (e: unknown) {
    pwError.value = toErrorMessage(e, t('profile.passwordErrorGeneric'))
  } finally {
    pwSubmitting.value = false
  }
}

const passkeys     = ref<PasskeyInfo[]>([])
const loadError    = ref('')
const actionError  = ref('')
const actionBusy   = ref(false)
const newKeyName   = ref('')
const showNameForm = ref(false)

// --- TOTP state ---
const totpEnabled   = ref(false)
const totpError     = ref('')
const totpBusy      = ref(false)
const totpSecret    = ref('')
const totpUri       = ref('')
const totpCode      = ref('')
const totpSetupStep = ref<'idle' | 'confirm'>('idle')

// --- Preferences state ---
const fabVisible    = ref(true)
const prefsLoading  = ref(false)
const prefsError    = ref('')

async function loadPrefs() {
  prefsLoading.value = true
  try {
    const { preferences } = await getUserPreferences()
    fabVisible.value = preferences['editor_fab_visible'] !== 'false'
  } catch (e: unknown) {
    prefsError.value = toErrorMessage(e, 'Failed to load preferences')
  } finally {
    prefsLoading.value = false
  }
}

async function setFabVisible(v: boolean) {
  fabVisible.value = v
  prefsError.value = ''
  try {
    await updateUserPreferences({ editor_fab_visible: v ? 'true' : 'false' })
  } catch (e: unknown) {
    prefsError.value = toErrorMessage(e, 'Failed to save preference')
    fabVisible.value = !v
  }
}

async function fetchPasskeys() {
  try {
    passkeys.value = await listPasskeys()
  } catch (e: unknown) {
    loadError.value = toErrorMessage(e, 'Failed to load passkeys')
  }
}

async function fetchTotpStatus() {
  try {
    const { enabled } = await getTotpStatus()
    totpEnabled.value = enabled
  } catch {
    // Non-fatal: leave as false
  }
}

onMounted(() => {
  fetchPasskeys()
  fetchTotpStatus()
  loadPrefs()
})

async function onStartTotpSetup() {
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
    totpEnabled.value   = true
    totpSetupStep.value = 'idle'
    totpCode.value      = ''
    totpSecret.value    = ''
  } catch (e: unknown) {
    totpError.value = toErrorMessage(e, 'Invalid code')
  } finally {
    totpBusy.value = false
  }
}

const totpDeleteAction = useConfirmAction<void>()

function askRemoveTotp() {
  totpDeleteAction.request(undefined)
}

async function executeRemoveTotp() {
  await totpDeleteAction.execute(async () => {
    totpError.value = ''
    totpBusy.value  = true
    try {
      await deleteTotp()
      totpEnabled.value = false
    } catch (e: unknown) {
      totpError.value = toErrorMessage(e, 'Failed to remove TOTP')
      throw e
    } finally {
      totpBusy.value = false
    }
  })
}

function copySecret() {
  navigator.clipboard.writeText(totpSecret.value).catch(() => {})
}

function formatDate(ts: number): string {
  return new Date(ts * 1000).toLocaleDateString(undefined, {
    year: 'numeric', month: 'short', day: 'numeric',
  })
}

async function onAddPasskey() {
  const name = newKeyName.value.trim()
  if (!name) return
  actionError.value = ''
  actionBusy.value  = true
  try {
    const { state_id, options } = await startPasskeyRegistration()
    const credential = await startRegistration({ optionsJSON: extractPublicKey(options) as unknown as PublicKeyCredentialCreationOptionsJSON })
    const info = await finishPasskeyRegistration(state_id, name, credential)
    passkeys.value.push(info)
    newKeyName.value   = ''
    showNameForm.value = false
  } catch (e: unknown) {
    const msg = toErrorMessage(e, 'Registration failed')
    if (!msg.toLowerCase().includes('cancel') && !msg.toLowerCase().includes('abort')) {
      actionError.value = msg || 'Registration failed'
    }
  } finally {
    actionBusy.value = false
  }
}

async function onDelete(id: number) {
  actionError.value = ''
  actionBusy.value  = true
  try {
    await deletePasskey(id)
    passkeys.value = passkeys.value.filter(p => p.id !== id)
  } catch (e: unknown) {
    actionError.value = toErrorMessage(e, 'Delete failed')
  } finally {
    actionBusy.value = false
  }
}
</script>

<template>
  <div class="p-8 max-w-2xl">
    <div class="flex items-baseline justify-between mb-6">
      <h1 class="text-xl font-semibold text-admin-fg">Profile</h1>
      <RouterLink to="/settings/editor" class="shrink-0 inline-flex items-center gap-1 text-xs text-admin-accent hover:underline">
        {{ t('profile.editorSettingsLink') }}
        <span class="i-carbon-arrow-right text-xs"></span>
      </RouterLink>
    </div>

    <!-- User info -->
    <section class="bg-admin-surface rounded-xl border border-admin-border p-5 mb-6">
      <h2 class="text-sm font-semibold text-admin-fg uppercase tracking-wide mb-3">Account</h2>
      <div class="space-y-1 text-sm text-admin-muted">
        <div class="flex gap-2">
          <span class="text-admin-muted w-28">Username</span>
          <span class="font-mono">{{ user?.username }}</span>
        </div>
        <div class="flex gap-2">
          <span class="text-admin-muted w-28">Role</span>
          <span>{{ user?.role }}</span>
        </div>
        <div v-if="user?.display_name" class="flex gap-2">
          <span class="text-admin-muted w-28">Display name</span>
          <span>{{ user.display_name }}</span>
        </div>
      </div>
    </section>

    <!-- Change password -->
    <section
      class="bg-admin-surface rounded-xl border border-admin-border p-5 mb-6"
      data-testid="profile-password"
    >
      <h2 class="text-sm font-semibold text-admin-fg uppercase tracking-wide mb-4">
        {{ t('profile.passwordSection') }}
      </h2>

      <div
        v-if="pwError"
        class="text-sm text-red-700 bg-red-50 border border-red-200 rounded-lg px-3 py-2 mb-3"
      >
        {{ pwError }}
      </div>
      <div
        v-if="pwSuccess"
        class="text-sm text-emerald-700 bg-emerald-50 border border-emerald-200 rounded-lg px-3 py-2 mb-3 flex items-center gap-2"
      >
        <div class="i-carbon-checkmark-filled text-emerald-600 shrink-0"></div>
        {{ t('profile.passwordSuccess') }}
      </div>

      <form class="space-y-3" @submit.prevent="submitPassword">
        <div>
          <label class="block text-xs text-admin-muted mb-1">{{ t('profile.passwordCurrentLabel') }}</label>
          <input
            v-model="pwCurrent"
            type="password"
            autocomplete="current-password"
            required
            data-testid="profile-password-current"
            class="input-base w-full"
            :disabled="pwSubmitting"
          />
        </div>
        <div>
          <label class="block text-xs text-admin-muted mb-1">{{ t('profile.passwordNewLabel') }}</label>
          <input
            v-model="pwNew"
            type="password"
            autocomplete="new-password"
            required
            data-testid="profile-password-new"
            class="input-base w-full"
            :disabled="pwSubmitting"
          />
        </div>
        <div>
          <label class="block text-xs text-admin-muted mb-1">{{ t('profile.passwordConfirmLabel') }}</label>
          <input
            v-model="pwConfirm"
            type="password"
            autocomplete="new-password"
            required
            data-testid="profile-password-confirm"
            class="input-base w-full"
            :disabled="pwSubmitting"
          />
        </div>
        <div class="flex justify-end pt-1">
          <button
            type="submit"
            class="btn-primary"
            data-testid="profile-password-submit"
            :disabled="pwSubmitting || !pwCurrent || !pwNew || !pwConfirm"
          >
            {{ pwSubmitting ? t('profile.passwordSubmitting') : t('profile.passwordSubmit') }}
          </button>
        </div>
      </form>
    </section>

    <!-- Public contributions opt-in -->
    <section
      class="bg-admin-surface rounded-xl border border-admin-border p-5 mb-6"
      data-testid="profile-public-contributions"
    >
      <h2 class="text-sm font-semibold text-admin-fg uppercase tracking-wide mb-4">
        {{ t('profile.publicContributionsSection') }}
      </h2>
      <div class="flex items-center justify-between py-2">
        <div class="pr-4">
          <div class="text-sm text-admin-fg">
            {{ t('profile.publicContributionsToggle') }}
          </div>
          <p class="text-xs text-admin-muted mt-0.5">
            {{ t('profile.publicContributionsHelp') }}
          </p>
        </div>
        <ToggleSwitch
          :model-value="publicContributions"
          data-testid="profile-public-contributions-toggle"
          @update:model-value="setPublicContributions"
        />
      </div>
      <p class="text-xs text-admin-muted mt-2">
        {{ t('profile.publicContributionsNote') }}
      </p>
      <p
        v-if="publicContributionsSaved"
        class="text-xs text-emerald-600 mt-2"
      >
        {{ t('profile.publicContributionsSaved') }}
      </p>
    </section>

    <!-- Passkeys -->
    <section class="bg-admin-surface rounded-xl border border-admin-border p-5">
      <div class="flex items-center justify-between mb-4">
        <h2 class="text-sm font-semibold text-admin-fg uppercase tracking-wide">Passkeys</h2>
        <button
          class="btn-secondary flex items-center gap-1.5"
          :disabled="actionBusy"
          @click="showNameForm = !showNameForm"
        >
          <div class="i-carbon-add text-base"></div>
          Add passkey
        </button>
      </div>

      <!-- Error -->
      <div
        v-if="actionError || loadError"
        class="text-sm text-red-700 bg-red-50 border border-red-200 rounded-lg px-3 py-2 mb-3"
      >
        {{ actionError || loadError }}
      </div>

      <!-- Name form -->
      <form
        v-if="showNameForm"
        class="flex gap-2 mb-4"
        @submit.prevent="onAddPasskey"
      >
        <input
          v-model="newKeyName"
          type="text"
          placeholder="Passkey name (e.g. MacBook Touch ID)"
          maxlength="64"
          required
          class="input-base flex-1"
          :disabled="actionBusy"
        />
        <button
          type="submit"
          class="btn-primary"
          :disabled="actionBusy || !newKeyName.trim()"
        >
          Register
        </button>
        <button
          type="button"
          class="btn-secondary"
          @click="showNameForm = false; newKeyName = ''"
        >
          Cancel
        </button>
      </form>

      <!-- Passkey list -->
      <div v-if="passkeys.length === 0 && !loadError" class="text-sm text-admin-muted py-4 text-center">
        No passkeys registered yet.
      </div>
      <div class="divide-y divide-admin-border">
        <ItemRow v-for="pk in passkeys" :key="pk.id">
          <div class="i-carbon-fingerprint text-xl text-admin-muted shrink-0"></div>
          <div class="flex-1 min-w-0">
            <div class="text-sm font-medium text-admin-fg truncate">{{ pk.name }}</div>
            <div class="text-xs text-admin-muted">
              Added {{ formatDate(pk.created_at) }}
              <template v-if="pk.last_used_at">
                · Last used {{ formatDate(pk.last_used_at) }}
              </template>
            </div>
          </div>
          <button
            class="btn-danger"
            :disabled="actionBusy"
            @click="onDelete(pk.id)"
          >
            Remove
          </button>
        </ItemRow>
      </div>
    </section>

    <!-- Two-factor authentication -->
    <section class="bg-admin-surface rounded-xl border border-admin-border p-5 mt-6">
      <h2 class="text-sm font-semibold text-admin-fg uppercase tracking-wide mb-4">
        Two-factor authentication
      </h2>

      <div
        v-if="totpError"
        class="text-sm text-red-700 bg-red-50 border border-red-200 rounded-lg px-3 py-2 mb-3"
      >
        {{ totpError }}
      </div>

      <!-- Enrolled state -->
      <template v-if="totpEnabled">
        <div class="flex items-center gap-3 mb-3">
          <div class="i-carbon-checkmark-filled text-green-500 text-lg shrink-0"></div>
          <span class="text-sm text-admin-fg">Authenticator app is set up.</span>
        </div>
        <button
          class="btn-danger"
          :disabled="totpBusy"
          @click="askRemoveTotp"
        >
          Remove authenticator app
        </button>
      </template>

      <!-- Not enrolled: idle -->
      <template v-else-if="totpSetupStep === 'idle'">
        <p class="text-sm text-admin-muted mb-3">
          No authenticator app configured. Add one to require a time-based code on sign-in.
        </p>
        <button
          class="btn-secondary"
          :disabled="totpBusy"
          @click="onStartTotpSetup"
        >
          {{ totpBusy ? 'Generating…' : 'Set up authenticator app' }}
        </button>
      </template>

      <!-- Setup: confirm step -->
      <template v-else>
        <div class="space-y-3">
          <p class="text-sm text-admin-muted">
            Add this key to your authenticator app (Google Authenticator, Aegis, etc.),
            then enter the 6-digit code to confirm.
          </p>
          <div class="flex items-center gap-2">
            <code class="flex-1 text-xs font-mono bg-admin-surface rounded px-3 py-2 tracking-widest select-all break-all">
              {{ totpSecret }}
            </code>
            <button class="text-xs text-admin-accent hover:text-admin-accent shrink-0" @click="copySecret">
              Copy
            </button>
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
            class="text-xs text-admin-muted hover:text-admin-muted"
            @click="totpSetupStep = 'idle'; totpCode = ''; totpSecret = ''"
          >
            Cancel
          </button>
        </div>
      </template>
    </section>

    <!-- Preferences -->
    <section class="bg-admin-surface rounded-xl border border-admin-border p-5 mt-6">
      <h2 class="text-sm font-semibold text-admin-fg uppercase tracking-wide mb-4">Preferences</h2>

      <div
        v-if="prefsError"
        class="text-sm text-red-700 bg-red-50 border border-red-200 rounded-lg px-3 py-2 mb-3"
      >
        {{ prefsError }}
      </div>

      <div class="flex items-center justify-between py-2">
        <div class="pr-4">
          <div class="text-sm text-admin-fg">Show "New post" button on site</div>
          <p class="text-xs text-admin-muted mt-0.5">
            A floating button on every public page for quick post creation.
          </p>
        </div>
        <ToggleSwitch
          :model-value="fabVisible"
          @update:model-value="setFabVisible"
        />
      </div>
    </section>
  </div>

  <!-- useConfirmAction<void>() has no payload, so a pending request holds
       `undefined` — falsy, like the initial `null`. Compare to `null`
       explicitly rather than `v-if="pending.value"` or it never opens. -->
  <ConfirmModal
    v-if="totpDeleteAction.pending.value !== null"
    :title="t('profile.totp.removeConfirmTitle')"
    :message="t('profile.totp.removeConfirmMessage')"
    :confirm-label="t('profile.totp.removeConfirmLabel')"
    :loading="totpDeleteAction.loading.value"
    variant="danger"
    @confirm="executeRemoveTotp"
    @cancel="totpDeleteAction.cancel"
  />
</template>
