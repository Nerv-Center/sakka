<script setup lang="ts">
import { ref, reactive, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSettings, patchInstanceSettings, listUsers } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useSettingCommit } from '@/composables/useSettingCommit'
import { INSTANCE_SCOPE } from '@/settings/scope'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import FormField from '@/components/ui/FormField.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'
import SecurityZonePolicy from './SecurityZonePolicy.vue'
import type { UserEntry } from '@/api/types'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import overrideMessages from '@/i18n/locales/security-overrides.en.json'
import {
  buildMacConfig, defaultZonePolicies, hasEnforcedMfa, lowersProtection, normalizeUserId, parseMacConfig,
  type MacConfig, type UserOverride, type ZonePolicies, type ZonePolicy,
} from './security-policy'

const { t } = useI18n()
const { t: tOverrides } = useI18n<{ message: typeof overrideMessages }, 'en'>({ useScope: 'local', messages: { en: overrideMessages } })

type ZoneName = 'local' | 'lan' | 'wan'

const ZONES: { key: ZoneName; label: string; icon: string }[] = [
  { key: 'local', label: t('settings.securitySettings.zones.local'), icon: 'i-carbon-laptop' },
  { key: 'lan', label: t('settings.securitySettings.zones.lan'), icon: 'i-carbon-network-2' },
  { key: 'wan', label: t('settings.securitySettings.zones.wan'), icon: 'i-carbon-earth' },
]
const zoneLabel = (key: string) => ZONES.find(zone => zone.key === key)?.label ?? key

// System tier is binary after the 5→2-tier migration: every account is either
// `admin` or `user`. (Editorial roles are per-space, not WAN/MFA-policy roles.)
const ROLES = ['admin', 'user'] as const

function zoneStatusText(policies: ZonePolicies, role: string): string {
  const allowed = ZONES.filter(z => policies[z.key].allowed).length
  const required = ZONES.filter(z => policies[z.key].allowed && (hasEnforcedMfa(role, z.key) || policies[z.key].mfa === 'required')).length
  const parts: string[] = []
  parts.push(`${allowed}/3 ${t('settings.securitySettings.zoneStatus.zones')}`)
  if (required > 0) parts.push(`${required} ${t('settings.securitySettings.zoneStatus.mfaRequired')}`)
  return parts.join(', ')
}

// ── State ──

const error = ref('')
const ready = ref(false)
const accounts = ref<UserEntry[]>([])
const usersUnavailable = ref(false)
const rolePolicies = reactive<Record<string, ZonePolicies>>({})
const expandedRoles = reactive<Record<string, boolean>>({})

const userOverrides = ref<UserOverride[]>([])
const addingUser = ref(false)
const newUserId = ref('')
const newUserError = ref('')
const blob = useSettingCommit<string>({
  scope: INSTANCE_SCOPE,
  key: 'security.mac_config',
  initial: '',
  mode: 'atomic',
  commitFn: async json => { await patchInstanceSettings({ 'security.mac_config': json }) },
  fallbackError: t('settings.row.couldNotSave'),
})

interface PolicyChange {
  before: MacConfig
  after: MacConfig
  role: string
  zone: string
  /** Set when the change adds the override typed into the User ID row. */
  addsOverride?: boolean
}

type ConfirmationKind = 'lowering' | 'override'
interface PendingChange { change: PolicyChange; kind: ConfirmationKind }

const pendingChange = ref<PendingChange | null>(null)
const failedChange = ref<PolicyChange | null>(null)
const saved = ref(false)
const pageBusy = computed(() => blob.busy.value || pendingChange.value !== null)

// Missing policies have the same defaults as the server.
for (const role of ROLES) {
  rolePolicies[role] = defaultZonePolicies()
  expandedRoles[role] = role === 'admin'
}

// ── Load ──

function applyMacConfig(config: MacConfig): void {
  // Preserve unshown role entries during whole-policy commits.
  for (const role of Object.keys(rolePolicies)) delete rolePolicies[role]
  Object.assign(rolePolicies, config.roles)
  for (const role of ROLES) rolePolicies[role] ??= defaultZonePolicies()
  userOverrides.value = Object.entries(config.users).map(([userId, policies]) => ({ userId, policies }))
}

async function loadSettings() {
  ready.value = false
  error.value = ''
  const settings = await getSettings()
  try {
    applyMacConfig(parseMacConfig(settings.runtime_settings['security.mac_config']))
  } catch {
    throw new Error(t('settings.securitySettings.invalidPolicy'))
  }
  usersUnavailable.value = false
  accounts.value = await listUsers().catch(() => {
    usersUnavailable.value = true
    return []
  })

  addingUser.value = false
  newUserId.value = ''
  const loaded = JSON.stringify(buildMacConfig(rolePolicies, userOverrides.value))
  blob.value.value = loaded
  blob.stored.value = loaded
  ready.value = true
}

const { loading } = usePageLoad(loadSettings, error)
async function _handleReload() {
  loading.value = true
  try { await loadSettings() } catch (cause) { error.value = cause instanceof Error ? cause.message : t('settings.securitySettings.invalidPolicy') }
  finally { loading.value = false }
}
function accountRole(id: string) { return accounts.value.find(account => String(account.id) === id)?.role }
function accountLabel(id: string) {
  const account = accounts.value.find(account => String(account.id) === id)
  return account ? account.username : t('settings.securitySettings.userOverrides.userLabel', { id })
}

function snapshot(): MacConfig {
  return buildMacConfig(rolePolicies, userOverrides.value)
}

async function commitChange(change: PolicyChange): Promise<void> {
  saved.value = false
  applyMacConfig(change.after)
  failedChange.value = change
  await blob.commit(JSON.stringify(change.after))
  if (blob.state.value === 'error') {
    applyMacConfig(change.before)
    if (change.addsOverride) {
      newUserError.value = blob.error.value
      dismissPolicyError()
    }
  } else {
    failedChange.value = null
    saved.value = true
    if (change.addsOverride) closeAddForm()
  }
}

function submitChange(
  change: PolicyChange,
  beforePolicy?: ZonePolicy,
  afterPolicy?: ZonePolicy,
  forceConfirm = false,
): void {
  if (pageBusy.value || !ready.value) return
  if (forceConfirm || (beforePolicy && afterPolicy && lowersProtection(beforePolicy, afterPolicy))) {
    pendingChange.value = { change, kind: forceConfirm ? 'override' : 'lowering' }
    return
  }
  void commitChange(change)
}

function changeRoleZone(role: string, zone: ZoneName, patch: Partial<ZonePolicy>): void {
  if (patch.mfa && hasEnforcedMfa(role, zone)) return
  if (pageBusy.value || !ready.value) return
  const before = snapshot()
  const after = snapshot()
  const beforePolicy = before.roles[role]![zone]
  const afterPolicy = { ...beforePolicy, ...patch }
  after.roles[role]![zone] = afterPolicy
  submitChange({ before, after, role, zone }, beforePolicy, afterPolicy)
}

function changeUserZone(userId: string, zone: ZoneName, patch: Partial<ZonePolicy>): void {
  if (patch.mfa && hasEnforcedMfa(accountRole(userId), zone)) return
  if (pageBusy.value || !ready.value) return
  const before = snapshot()
  const after = snapshot()
  const beforePolicy = before.users[userId]![zone]
  const afterPolicy = { ...beforePolicy, ...patch }
  after.users[userId]![zone] = afterPolicy
  submitChange({ before, after, role: userId, zone }, beforePolicy, afterPolicy)
}

function cancelPendingChange(): void {
  pendingChange.value = null
}

function confirmPendingChange(): void {
  const pending = pendingChange.value
  if (!pending) return
  pendingChange.value = null
  void commitChange(pending.change)
}

async function retryFailedChange(): Promise<void> {
  const change = failedChange.value
  if (!change || blob.busy.value) return
  saved.value = false
  applyMacConfig(change.after)
  await blob.retry()
  if (blob.state.value === 'error') {
    applyMacConfig(change.before)
  } else {
    failedChange.value = null
    saved.value = true
  }
}

function dismissPolicyError(): void {
  failedChange.value = null
  blob.clear()
}

// ── User override actions ──

function closeAddForm() {
  addingUser.value = false
  newUserId.value = ''
  newUserError.value = ''
}

function addUserOverride() {
  if (pageBusy.value || !ready.value) return
  const id = normalizeUserId(newUserId.value)
  if (!id) {
    newUserError.value = t('settings.securitySettings.invalidUserId')
    return
  }
  if (userOverrides.value.some(o => o.userId === id)) return
  const before = snapshot()
  const after = snapshot()
  after.users[id] = defaultZonePolicies()
  submitChange({ before, after, role: id, zone: 'all zones', addsOverride: true }, undefined, undefined, true)
}

function removeUserOverride(index: number) {
  if (pageBusy.value || !ready.value) return
  const before = snapshot()
  const after = snapshot()
  const userId = userOverrides.value[index]?.userId
  if (!userId) return
  delete after.users[userId]
  submitChange({ before, after, role: userId, zone: 'all zones' }, undefined, undefined, true)
}

// ── Warnings ──

function wanWarning(policies: ZonePolicies, role: string | undefined): string {
  if (role === 'admin' || !policies.wan.allowed || policies.wan.mfa === 'required') return ''
  if (!role) return t('settings.securitySettings.wanWarning.unknownRole')
  return t(policies.wan.mfa === 'exempt' ? 'settings.securitySettings.wanWarning.exempt' : 'settings.securitySettings.wanWarning.optional')
}

function _handleAddUserKeydown(event: KeyboardEvent) {
  if (event.key === 'Enter') {
    event.preventDefault()
    addUserOverride()
  } else if (event.key === 'Escape') {
    closeAddForm()
  }
}
</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('settings.securitySettings.loadingSettings')" />
  <div v-else class="security-settings max-w-2xl" data-testid="security-settings">
    <div v-if="!ready">
      <ErrorBanner role="alert" :message="error" :dismissible="false" />
      <button class="btn-secondary" data-testid="security-load-retry" @click="_handleReload">{{ t('settings.row.retry') }}</button>
    </div>
    <template v-else>
      <SectionCard data-setting-id="mac-config" :title="t('settings.securitySettings.acp.title')">
        <p class="save-status" role="status" aria-live="polite">{{ blob.busy.value ? t('settings.row.saving') : saved ? t('settings.row.saved') : '' }}</p>
        <div v-if="blob.error.value" data-testid="security-policy-error">
          <ErrorBanner role="alert" :message="blob.error.value" @dismiss="dismissPolicyError" />
          <button class="btn-secondary text-xs mb-4" data-testid="security-policy-retry" :disabled="blob.busy.value" @click="retryFailedChange">{{ t('settings.row.retry') }}</button>
        </div>

        <div v-for="role in ROLES" :key="role" class="role-policy" :data-role-panel="role">
          <DisclosureSection :title="t(`roles.${role}`)" :open="expandedRoles[role]" size="sm" flush @update:open="expandedRoles[role] = $event">
            <template #header-right><span class="role-summary">{{ zoneStatusText(rolePolicies[role]!, role) }}</span></template>
            <SecurityZonePolicy
              v-for="zone in ZONES"
              :key="zone.key"
              :data-role="role"
              :data-zone="zone.key"
              :policy="rolePolicies[role]![zone.key]"
              :subject="t(`roles.${role}`)"
              :label="zone.label"
              :icon="zone.icon"
              :enforced-mfa="hasEnforcedMfa(role, zone.key)"
              :disabled="pageBusy"
              @change="changeRoleZone(role, zone.key, $event)"
            />
          </DisclosureSection>
          <p v-if="wanWarning(rolePolicies[role]!, role)" class="policy-warning" data-testid="wan-mfa-warning">
            <span class="i-carbon-warning-alt shrink-0" aria-hidden="true" />
            <span>{{ wanWarning(rolePolicies[role]!, role) }}</span>
          </p>
        </div>
      </SectionCard>

      <SectionCard :title="t('settings.securitySettings.userOverrides.title')" :description="tOverrides('userOverrides.description')" class="mt-5">
        <p v-if="usersUnavailable" class="policy-help mb-4">{{ t('settings.securitySettings.userOverrides.lookupUnavailable') }}</p>
        <div v-for="(override, idx) in userOverrides" :key="override.userId" :data-user-id="override.userId" class="override-policy">
          <div class="override-heading">
            <h3>{{ accountLabel(override.userId) }}<span v-if="accountRole(override.userId)" class="account-role">{{ t(`roles.${accountRole(override.userId)}`) }}</span></h3>
            <button class="btn-secondary text-xs" data-testid="security-remove-override" :disabled="pageBusy" @click="removeUserOverride(idx)">{{ t('settings.securitySettings.userOverrides.remove') }}</button>
          </div>
          <p v-if="wanWarning(override.policies, accountRole(override.userId))" class="policy-warning">
            <span class="i-carbon-warning-alt shrink-0" aria-hidden="true" /><span>{{ wanWarning(override.policies, accountRole(override.userId)) }}</span>
          </p>
          <SecurityZonePolicy
            v-for="zone in ZONES" :key="zone.key" :data-zone="zone.key"
            :policy="override.policies[zone.key]" :subject="accountLabel(override.userId)"
            :label="zone.label" :icon="zone.icon"
            :enforced-mfa="hasEnforcedMfa(accountRole(override.userId), zone.key)" :disabled="pageBusy"
            @change="changeUserZone(override.userId, zone.key, $event)"
          />
        </div>
        <p v-if="!userOverrides.length" class="policy-help mb-4">{{ t('settings.securitySettings.userOverrides.none') }}</p>
        <FormField v-if="addingUser" layout="row" class="override-add" data-testid="security-add-row" :label="t('settings.securitySettings.userOverrides.placeholder')" :hint="newUserError" :invalid="!!newUserError">
          <template #default="{ id, hintId }">
            <input :id="id" v-model="newUserId" type="text" inputmode="numeric" data-testid="security-new-user-id" class="input-base override-add__input" :disabled="pageBusy" :aria-invalid="newUserError ? 'true' : undefined" :aria-describedby="newUserError ? hintId : undefined" @input="newUserError = ''" @keydown="_handleAddUserKeydown">
            <button class="btn-primary text-xs" data-testid="security-confirm-add-override" :disabled="pageBusy" @click="addUserOverride">{{ t('settings.securitySettings.userOverrides.add') }}</button>
            <button class="btn-secondary text-xs" :disabled="pageBusy" @click="closeAddForm">{{ t('settings.securitySettings.userOverrides.cancel') }}</button>
          </template>
        </FormField>
        <button v-else class="btn-secondary text-xs" data-testid="security-add-override" :disabled="pageBusy" @click="addingUser = true; newUserError = ''">
          <span class="i-carbon-add" aria-hidden="true" />{{ t('settings.securitySettings.userOverrides.addOverride') }}
        </button>
      </SectionCard>
    </template>
  </div>
  <ConfirmModal
    v-if="pendingChange"
    :title="pendingChange.kind === 'override' ? t('settings.securitySettings.overrideConfirm.title') : t('settings.securitySettings.confirm.title')"
    :message="pendingChange.kind === 'override'
      ? t(pendingChange.change.after.users[pendingChange.change.role] ? 'settings.securitySettings.overrideConfirm.addMessage' : 'settings.securitySettings.overrideConfirm.removeMessage', { userId: pendingChange.change.role })
      : t('settings.securitySettings.confirm.message', { role: pendingChange.change.role, zone: zoneLabel(pendingChange.change.zone) })"
    :confirm-label="t('settings.securitySettings.confirm.confirm')" variant="danger"
    @confirm="confirmPendingChange" @cancel="cancelPendingChange"
  />
</template>

<style scoped>
.security-settings { container: security / inline-size; }
.policy-help { font-size: .75rem; line-height: 1.6; color: var(--admin-muted); }
.save-status { min-height: 1.25rem; margin-bottom: .75rem; color: var(--admin-muted); font-size: .75rem; }
.role-policy { border-top: 1px solid var(--admin-border); padding: .5rem 0; }
.role-summary { font-size: .6875rem; line-height: 1.4; text-align: right; color: var(--admin-muted); }
.policy-warning { display: flex; align-items: flex-start; gap: .5rem; padding: .75rem; margin: .25rem 0 .5rem; border-radius: .375rem; background: color-mix(in srgb, var(--admin-warning) 10%, var(--admin-surface)); color: var(--admin-fg); font-size: .75rem; line-height: 1.6; }
.policy-warning > :first-child { margin-top: .2rem; color: var(--admin-warning); }
.override-policy { padding: .75rem 0; border-top: 1px solid var(--admin-border); }
.override-heading { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: .75rem; }
.override-heading h3 { color: var(--admin-fg); font-size: .8125rem; overflow-wrap: anywhere; min-width: 0; }
.account-role { display: inline-block; margin-left: .5rem; padding: .0625rem .5rem; border-radius: 999px; background: var(--admin-accent-soft); font-size: .75rem; font-weight: 400; color: var(--admin-muted); }
.form-field--row.override-add { grid-template-columns: minmax(0, 1fr) auto; }
.override-add :deep(.form-field__control) { display: flex; flex-wrap: wrap; align-items: center; gap: .5rem; }
.override-add__input { width: 320px; max-width: 100%; }
</style>
