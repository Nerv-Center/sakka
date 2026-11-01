<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSpaceCustomizationPolicy, setSpaceCustomizationPolicy, getSpaceInvitePolicy, setSpaceInvitePolicy } from '@/api/client'
import { INSTANCE_SCOPE } from '@/settings/scope'
import { SPACE_ROLE_ORDER, isSpaceRole, type SpaceRole } from '@/settings/space-roles'
import { toErrorMessage } from '@/utils/error'
import SettingRow from '@/components/settings/SettingRow.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import { usePageLoad } from '@/composables/usePageLoad'

const props = defineProps<{ space: string }>()
const { t, te } = useI18n()
const policy = ref<Awaited<ReturnType<typeof getSpaceCustomizationPolicy>> | null>(null)
const ceiling = ref<SpaceRole | null>(null)
const error = ref('')
const retrying = ref(false)
const { loading } = usePageLoad(load, error)

const roleOptions = computed(() => SPACE_ROLE_ORDER.map(role => ({
  slug: role,
  name: t(`settings.spacePermissions.roles.${role}.name`),
  description: te(`settings.spacePermissions.roles.${role}.description`) ? t(`settings.spacePermissions.roles.${role}.description`) : undefined,
})))
function assignableRoles(value: unknown) {
  if (!isSpaceRole(value)) return ''
  return roleOptions.value.slice(0, SPACE_ROLE_ORDER.indexOf(value) + 1).map(role => role.name).join(', ')
}

async function load() {
  error.value = ''
  const [customization, invitation] = await Promise.allSettled([
    getSpaceCustomizationPolicy(props.space), getSpaceInvitePolicy(props.space),
  ])
  const errors: string[] = []
  policy.value = customization.status === 'fulfilled' ? customization.value : null
  if (customization.status === 'rejected') errors.push(toErrorMessage(customization.reason, t('settings.spacePermissions.loadError')))
  ceiling.value = null
  if (invitation.status === 'fulfilled') {
    if (isSpaceRole(invitation.value.role_ceiling)) ceiling.value = invitation.value.role_ceiling
    else errors.push(t('settings.spacePermissions.unsupportedRole'))
  } else errors.push(toErrorMessage(invitation.reason, t('settings.spacePermissions.loadError')))
  error.value = errors.map(message => (/[.!?]$/.test(message) ? message : `${message}.`)).join(' ')
}
async function _handleReload() {
  if (retrying.value) return
  retrying.value = true
  try { await load() } finally { retrying.value = false }
}
async function _handleCustomization(next: unknown) {
  await setSpaceCustomizationPolicy(props.space, { allow_space_admins: next === true })
}
async function _handleCeiling(next: unknown) {
  if (!isSpaceRole(next)) throw new Error(t('settings.spacePermissions.unsupportedRole'))
  await setSpaceInvitePolicy(props.space, { role_ceiling: next })
}
</script>

<template>
  <div class="space-policy" data-testid="space-permission-policy">
    <LoadingPlaceholder v-if="loading" />
    <div v-if="error">
      <ErrorBanner role="alert" :message="error" :dismissible="false" />
      <button type="button" class="btn-secondary" :disabled="retrying" @click="_handleReload">{{ t('settings.row.retry') }}</button>
    </div>

    <SectionCard v-if="policy" :title="t('settings.spacePermissions.customizationTitle')">
      <SettingRow
        key-name="allow-space-customization"
        :scope="INSTANCE_SCOPE"
        :initial-value="policy.allow_space_admins"
        :disabled="retrying"
        undoable
        control="toggle"
        :label="t('settings.spacePermissions.customizationLabel')"
        :commit-fn="_handleCustomization"
      >
        <template #default="{ value, commit, disabled, controlAttrs }">
          <div class="customization-control">
            <ToggleSwitch :model-value="value === true" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit" />
            <span class="policy-status">{{ t(value === true ? 'settings.spacePermissions.delegated' : 'settings.spacePermissions.siteOnly') }}</span>
          </div>
        </template>
      </SettingRow>
      <p class="policy-footnote">{{ t('settings.spacePermissions.customizationPreserved') }}</p>
    </SectionCard>

    <SectionCard v-if="ceiling !== null" :title="t('settings.spacePermissions.rolesTitle')">
      <SettingRow
        key-name="space-role-ceiling"
        :scope="INSTANCE_SCOPE"
        :initial-value="ceiling"
        :disabled="retrying"
        undoable
        control="text"
        commit-mode="atomic"
        multiline
        :label="t('settings.spacePermissions.ceilingLabel')"
        :commit-fn="_handleCeiling"
      >
        <template #default="{ value, commit, disabled, controlAttrs }">
          <div class="role-limit-control">
            <SearchSelect
              :model-value="String(value)"
              :options="roleOptions"
              :searchable="false"
              :clearable="false"
              :disabled="disabled"
              v-bind="controlAttrs"
              size="lg"
              full-width
              class="role-selector"
              data-testid="role-ceiling-select"
              @update:model-value="commit"
            />
            <p class="policy-footnote" data-testid="assignable-roles">{{ t('settings.spacePermissions.assignable', { roles: assignableRoles(value) }) }}</p>
          </div>
        </template>
      </SettingRow>

      <dl class="role-guide" data-testid="space-role-guide">
        <div v-for="role in roleOptions" :key="role.slug" class="role-guide-row">
          <dt>{{ role.name }}</dt>
          <dd v-if="role.description">{{ role.description }}</dd>
        </div>
      </dl>
      <p class="policy-footnote">{{ t('settings.spacePermissions.existingUnchanged') }}</p>
    </SectionCard>
  </div>
</template>

<style scoped>
.space-policy { display: grid; gap: 20px; min-width: 0; }
.customization-control { display: flex; align-items: center; gap: 10px; min-height: 44px; }
.policy-status { font-size: 0.75rem; color: var(--admin-fg); }
.policy-footnote { margin: 8px 0 0; color: var(--admin-muted); font-size: 0.75rem; line-height: 1.6; overflow-wrap: anywhere; }
.role-limit-control { width: 100%; padding-top: 8px; }
.role-selector { max-width: 22rem; }
.role-guide { margin: 20px 0 16px; border-block: 1px solid var(--admin-border); }
.role-guide-row { display: grid; grid-template-columns: 6.5rem minmax(0, 1fr); gap: 16px; padding: 12px 0; }
.role-guide-row + .role-guide-row { border-top: 1px solid var(--admin-border); }
.role-guide dt { margin: 0; font-size: 0.8125rem; font-weight: 600; color: var(--admin-fg); line-height: 1.5; }
.role-guide dd { margin: 0; font-size: 0.8125rem; color: var(--admin-muted); line-height: 1.5; }
@media (max-width: 400px) {
  .role-guide-row { grid-template-columns: minmax(0, 1fr); gap: 4px; }
}
</style>
