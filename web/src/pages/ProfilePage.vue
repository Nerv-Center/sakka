<script setup lang="ts">
import { ref, computed, onMounted, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { toErrorMessage } from '@/utils/error'
import {
  listPasskeys,
  deletePasskey,
  getTotpStatus,
  deleteTotp,
  getUserPreferences,
  updateUserPreferences,
  patchProfilePublicContributions,
  patchProfileDisplayName,
  changePassword,
} from '@/api/client'
import { useAuth } from '@/composables/useAuth'
import { useConfirmAction } from '@/composables/useConfirmAction'
import { usePasskeyEnrollment } from '@/composables/usePasskeyEnrollment'
import { useTotpEnrollment } from '@/composables/useTotpEnrollment'
import type { PasskeyInfo } from '@/api/types'
import SectionCard from '@/components/ui/SectionCard.vue'
import ItemRow from '@/components/ui/ItemRow.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import Badge from '@/components/ui/Badge.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import FormField from '@/components/ui/FormField.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'

const { t } = useI18n()
const { user } = useAuth()

// --- Display name (per-form save, like Change password below — not
// auto-save like the toggle-based cards) ---
const displayNameInput      = ref(user.value?.display_name ?? '')
const displayNameSubmitting = ref(false)
const displayNameError      = ref('')
const displayNameSaved      = ref(false)
let displayNameSavedTimer: number | null = null

const displayNameDirty = computed(() => displayNameInput.value !== (user.value?.display_name ?? ''))

watch(() => user.value?.display_name, (v) => {
  displayNameInput.value = v ?? ''
})

async function submitDisplayName() {
  displayNameError.value = ''
  displayNameSaved.value = false
  displayNameSubmitting.value = true
  try {
    const { display_name } = await patchProfileDisplayName(displayNameInput.value.trim())
    displayNameInput.value = display_name ?? ''
    if (user.value) user.value.display_name = display_name
    displayNameSaved.value = true
    if (displayNameSavedTimer !== null) window.clearTimeout(displayNameSavedTimer)
    displayNameSavedTimer = window.setTimeout(() => {
      displayNameSaved.value = false
      displayNameSavedTimer = null
    }, 2000)
  } catch (e: unknown) {
    displayNameError.value = toErrorMessage(e, t('profile.account.displayNameErrorGeneric'))
  } finally {
    displayNameSubmitting.value = false
  }
}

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

// --- Passkeys ---
const passkeys           = ref<PasskeyInfo[]>([])
const loadError           = ref('')
const passkeyDeleteBusy   = ref(false)
const passkeyDeleteError  = ref('')
const newKeyName          = ref('')
const showNameForm        = ref(false)

const {
  adding: passkeyAdding,
  error: passkeyAddError,
  addPasskey,
} = usePasskeyEnrollment({
  onEnrolled: (info) => {
    passkeys.value.push(info)
    newKeyName.value   = ''
    showNameForm.value = false
  },
  registrationFailedMessage: t('profile.passkeys.registrationFailed'),
})

// Any passkey action in flight (add or delete) — disables the whole card's
// controls the same way the pre-extraction single shared busy flag did.
const passkeyBusy  = computed(() => passkeyAdding.value || passkeyDeleteBusy.value)
const passkeyError = computed(() => passkeyAddError.value || loadError.value || passkeyDeleteError.value)

async function fetchPasskeys() {
  try {
    passkeys.value = await listPasskeys()
  } catch (e: unknown) {
    loadError.value = toErrorMessage(e, t('profile.passkeys.loadFailed'))
  }
}

async function onDeletePasskey(id: number) {
  passkeyDeleteError.value = ''
  passkeyDeleteBusy.value  = true
  try {
    await deletePasskey(id)
    passkeys.value = passkeys.value.filter(p => p.id !== id)
  } catch (e: unknown) {
    passkeyDeleteError.value = toErrorMessage(e, t('profile.passkeys.deleteFailed'))
  } finally {
    passkeyDeleteBusy.value = false
  }
}

function formatDate(ts: number): string {
  return new Date(ts * 1000).toLocaleDateString(undefined, {
    year: 'numeric', month: 'short', day: 'numeric',
  })
}

// --- Two-factor (TOTP) ---
const totpEnabled    = ref(false)
const totpEnrolledAt = ref<number | null>(null)

const {
  step: totpStep,
  secret: totpSecret,
  // `uri` (the otpauth:// link) is deliberately not consumed here — Profile
  // only ever showed the secret + code entry, never a clickable link;
  // MfaSetupPage's onboarding layout is the one that renders it.
  code: totpCode,
  starting: totpStarting,
  confirming: totpConfirming,
  error: totpSetupError,
  start: startTotpSetup,
  confirm: confirmTotp,
  copySecret,
  reset: cancelTotpSetup,
} = useTotpEnrollment({
  // Re-fetch, rather than just flipping totpEnabled, so a fresh enrolment
  // picks up its real enrolled_at instead of leaving the date line blank
  // until the next reload.
  onEnrolled: () => { fetchTotpStatus() },
  startFailedMessage: t('profile.totp.startFailed'),
  invalidCodeMessage: t('profile.totp.invalidCode'),
})

const totpDeleteError  = ref('')
const totpDisplayError = computed(() => totpSetupError.value || totpDeleteError.value)

const totpDeleteAction = useConfirmAction<void>()

function askRemoveTotp() {
  totpDeleteAction.request(undefined)
}

async function executeRemoveTotp() {
  await totpDeleteAction.execute(async () => {
    totpDeleteError.value = ''
    try {
      await deleteTotp()
      totpEnabled.value = false
      totpEnrolledAt.value = null
    } catch (e: unknown) {
      totpDeleteError.value = toErrorMessage(e, t('profile.totp.removeFailed'))
      throw e
    }
  })
}

async function fetchTotpStatus() {
  try {
    const { enabled, enrolled_at } = await getTotpStatus()
    totpEnabled.value = enabled
    totpEnrolledAt.value = enrolled_at ?? null
  } catch {
    // Non-fatal: leave as false
  }
}

// --- Preferences ---
const fabVisible    = ref(true)
const prefsLoading  = ref(false)
const prefsError    = ref('')

async function loadPrefs() {
  prefsLoading.value = true
  try {
    const { preferences } = await getUserPreferences()
    fabVisible.value = preferences['editor_fab_visible'] !== 'false'
  } catch (e: unknown) {
    prefsError.value = toErrorMessage(e, t('profile.preferences.loadFailed'))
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
    prefsError.value = toErrorMessage(e, t('profile.preferences.saveFailed'))
    fabVisible.value = !v
  }
}

onMounted(() => {
  fetchPasskeys()
  fetchTotpStatus()
  loadPrefs()
})
</script>

<template>
  <div class="p-8 max-w-[760px]">
    <div class="flex items-baseline justify-between mb-6">
      <h2 class="profile-heading">{{ t('profile.heading') }}</h2>
      <RouterLink to="/settings/editor" class="shrink-0 inline-flex items-center gap-1 text-xs text-admin-accent hover:underline">
        {{ t('profile.editorSettingsLink') }}
        <span class="i-carbon-arrow-right text-xs"></span>
      </RouterLink>
    </div>

    <!-- Account -->
    <SectionCard :title="t('profile.account.title')" data-testid="profile-account">
      <template #actions>
        <Badge variant="emerald" size="xs">{{ t('profile.account.signedInBadge') }}</Badge>
      </template>
      <dl class="grid grid-cols-[130px_1fr] gap-x-3.5 gap-y-1.5 text-sm">
        <dt class="text-admin-muted text-xs pt-px">{{ t('profile.account.usernameLabel') }}</dt>
        <dd class="font-mono text-admin-fg">{{ user?.username }}</dd>
        <dt class="text-admin-muted text-xs pt-px">{{ t('profile.account.roleLabel') }}</dt>
        <dd class="text-admin-fg">{{ user?.role }}</dd>
      </dl>

      <!-- Display name: its own per-form save, same doctrine as Change
           password below — not auto-save like the toggle cards. -->
      <form class="mt-3.5 flex items-end gap-2" @submit.prevent="submitDisplayName">
        <FormField :label="t('profile.account.displayNameLabel')" :hint="t('profile.account.displayNameHint')" class="flex-1">
          <template #default="{ id }">
            <input
              :id="id"
              v-model="displayNameInput"
              type="text"
              maxlength="64"
              data-testid="profile-display-name-input"
              class="input-base w-full"
              :disabled="displayNameSubmitting"
            />
          </template>
        </FormField>
        <button
          type="submit"
          class="btn-secondary shrink-0"
          data-testid="profile-display-name-submit"
          :disabled="displayNameSubmitting || !displayNameDirty"
        >
          {{ displayNameSubmitting ? t('profile.account.displayNameSaving') : t('profile.account.displayNameSave') }}
        </button>
      </form>
      <ErrorBanner
        v-if="displayNameError"
        :message="displayNameError"
        :dismissible="false"
        class="mt-2"
      />
      <p v-if="displayNameSaved" class="text-xs text-emerald-600 mt-2">
        {{ t('profile.account.displayNameSaved') }}
      </p>
    </SectionCard>

    <!-- Change password -->
    <SectionCard
      :title="t('profile.passwordSection')"
      :subtitle="t('profile.passwordSectionHint')"
      class="mt-5"
      data-testid="profile-password"
    >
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
    </SectionCard>

    <!-- Public contributions opt-in -->
    <SectionCard
      :title="t('profile.publicContributionsSection')"
      class="mt-5"
      data-testid="profile-public-contributions"
    >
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
          :aria-label="t('profile.publicContributionsToggle')"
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
    </SectionCard>

    <!-- Passkeys -->
    <SectionCard :title="t('profile.passkeys.title')" :subtitle="t('profile.passkeys.subtitle')" class="mt-5">
      <template #actions>
        <button
          class="btn-secondary flex items-center gap-1.5"
          :disabled="passkeyBusy"
          @click="showNameForm = !showNameForm"
        >
          <div class="i-carbon-add text-base"></div>
          {{ t('profile.passkeys.addButton') }}
        </button>
      </template>

      <!-- Error -->
      <div
        v-if="passkeyError"
        class="text-sm text-red-700 bg-red-50 border border-red-200 rounded-lg px-3 py-2 mb-3"
      >
        {{ passkeyError }}
      </div>

      <!-- Name form -->
      <form
        v-if="showNameForm"
        class="flex gap-2 mb-4"
        @submit.prevent="addPasskey(newKeyName)"
      >
        <input
          v-model="newKeyName"
          type="text"
          :placeholder="t('profile.passkeys.namePlaceholder')"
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
          {{ t('profile.passkeys.registerButton') }}
        </button>
        <button
          type="button"
          class="btn-secondary"
          @click="showNameForm = false; newKeyName = ''"
        >
          {{ t('profile.passkeys.cancelButton') }}
        </button>
      </form>

      <!-- Passkey list -->
      <div v-if="passkeys.length === 0 && !loadError" class="text-sm text-admin-muted py-4 text-center">
        {{ t('profile.passkeys.empty') }}
      </div>
      <div class="divide-y divide-admin-border">
        <ItemRow v-for="pk in passkeys" :key="pk.id">
          <div class="i-carbon-fingerprint text-xl text-admin-muted shrink-0"></div>
          <div class="flex-1 min-w-0">
            <div class="text-sm font-medium text-admin-fg truncate">{{ pk.name }}</div>
            <div class="text-xs text-admin-muted">
              {{ t('profile.passkeys.addedOn', { date: formatDate(pk.created_at) }) }}
              <template v-if="pk.last_used_at">
                · {{ t('profile.passkeys.lastUsedOn', { date: formatDate(pk.last_used_at) }) }}
              </template>
            </div>
          </div>
          <button
            class="btn-danger"
            :aria-label="`${t('profile.passkeys.removeButton')} — ${pk.name}`"
            :disabled="passkeyBusy"
            @click="onDeletePasskey(pk.id)"
          >
            {{ t('profile.passkeys.removeButton') }}
          </button>
        </ItemRow>
      </div>
    </SectionCard>

    <!-- Two-factor authentication -->
    <SectionCard :title="t('profile.totp.title')" :subtitle="t('profile.totp.subtitle')" class="mt-5">
      <template #actions>
        <Badge :variant="totpEnabled ? 'emerald' : 'gray'" size="xs">
          {{ totpEnabled ? t('profile.totp.enabledBadge') : t('profile.totp.notEnabledBadge') }}
        </Badge>
      </template>

      <div
        v-if="totpDisplayError"
        class="text-sm text-red-700 bg-red-50 border border-red-200 rounded-lg px-3 py-2 mb-3"
      >
        {{ totpDisplayError }}
      </div>

      <!-- Enrolled state -->
      <template v-if="totpEnabled">
        <ItemRow>
          <div class="i-carbon-two-factor-authentication text-xl text-admin-muted shrink-0"></div>
          <div class="flex-1 min-w-0">
            <div class="text-sm font-medium text-admin-fg">
              {{ t('profile.totp.enabledStatus') }}
            </div>
            <div v-if="totpEnrolledAt" class="text-xs text-admin-muted">
              {{ t('profile.totp.enrolledOn', { date: formatDate(totpEnrolledAt) }) }}
            </div>
          </div>
          <button
            class="btn-danger"
            :disabled="totpDeleteAction.loading.value"
            @click="askRemoveTotp"
          >
            {{ t('profile.totp.removeButton') }}
          </button>
        </ItemRow>
      </template>

      <!-- Not enrolled: idle -->
      <template v-else-if="totpStep === 'idle'">
        <p class="text-sm text-admin-muted mb-3">
          {{ t('profile.totp.notConfigured') }}
        </p>
        <button
          class="btn-secondary"
          :disabled="totpStarting"
          @click="startTotpSetup"
        >
          {{ totpStarting ? t('profile.totp.generating') : t('profile.totp.setupButton') }}
        </button>
      </template>

      <!-- Setup: confirm step -->
      <template v-else>
        <div class="space-y-3">
          <p class="text-sm text-admin-muted">
            {{ t('profile.totp.confirmNote') }}
          </p>
          <div class="flex items-center gap-2">
            <code class="flex-1 text-xs font-mono bg-admin-surface rounded px-3 py-2 tracking-widest select-all break-all">
              {{ totpSecret }}
            </code>
            <button class="text-xs text-admin-accent hover:text-admin-accent shrink-0" @click="copySecret">
              {{ t('profile.totp.copyButton') }}
            </button>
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
              {{ t('profile.totp.confirmButton') }}
            </button>
          </form>

          <button
            class="text-xs text-admin-muted hover:text-admin-muted"
            @click="cancelTotpSetup"
          >
            {{ t('profile.totp.cancelButton') }}
          </button>
        </div>
      </template>
    </SectionCard>

    <!-- Preferences -->
    <SectionCard :title="t('profile.preferences.title')" :subtitle="t('profile.preferences.subtitle')" class="mt-5">
      <div
        v-if="prefsError"
        class="text-sm text-red-700 bg-red-50 border border-red-200 rounded-lg px-3 py-2 mb-3"
      >
        {{ prefsError }}
      </div>

      <div class="flex items-center justify-between py-2">
        <div class="pr-4">
          <div class="text-sm text-admin-fg">{{ t('profile.preferences.fabLabel') }}</div>
          <p class="text-xs text-admin-muted mt-0.5">
            {{ t('profile.preferences.fabHint') }}
          </p>
        </div>
        <ToggleSwitch
          :model-value="fabVisible"
          :aria-label="t('profile.preferences.fabLabel')"
          @update:model-value="setFabVisible"
        />
      </div>
    </SectionCard>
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

<style scoped>
/* Same trio EditorSettingsPage.vue/SettingsPage.vue use for their content
   H2 (minus the eyebrow — Profile isn't inside SettingsShell, it's its own
   standalone page, so there's no rail section label to echo). */
.profile-heading {
  font-family: var(--admin-font-display);
  font-weight: 600;
  font-size: 26px;
  line-height: 1.2;
  color: var(--admin-fg);
}
</style>
