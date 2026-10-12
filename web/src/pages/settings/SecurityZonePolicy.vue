<script setup lang="ts">
import { computed, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import type { ZonePolicy } from './security-policy'

const props = defineProps<{
  policy: ZonePolicy
  label: string
  description: string
  icon: string
  subject: string
  enforcedMfa?: boolean
  disabled: boolean
}>()
const emit = defineEmits<{ change: [patch: Partial<ZonePolicy>] }>()
const { t } = useI18n()
const id = useId()
const mfaOptions = computed(() => (['optional', 'required', 'exempt'] as const).map(value => ({
  slug: value, name: t(`settings.securitySettings.mfa.${value}`),
})))
function _handleMfa(value: string | string[]) {
  if (props.disabled || props.enforcedMfa) return
  if (value === 'optional' || value === 'required' || value === 'exempt') emit('change', { mfa: value })
}
</script>

<template>
  <div class="network-policy">
    <div class="network-identity">
      <div class="network-heading">
        <span class="network-name"><span :class="icon" aria-hidden="true" />{{ label }}</span>
        <label class="network-access">
          <span>{{ t(policy.allowed ? 'settings.securitySettings.zones.allowed' : 'settings.securitySettings.zones.blocked') }}</span>
          <ToggleSwitch
            :model-value="policy.allowed"
            :aria-label="t('settings.securitySettings.accessLabel', { subject, zone: label })"
            :disabled="disabled"
            @update:model-value="emit('change', { allowed: $event })"
          />
        </label>
      </div>
      <p class="network-description">{{ description }}</p>
    </div>
    <div v-if="policy.allowed" class="network-mfa">
      <span class="mfa-label">{{ t('settings.securitySettings.mfa.label') }}</span>
      <div v-if="enforcedMfa" class="enforced-mfa" :aria-describedby="`${id}-hint`">
        <span class="i-carbon-locked" aria-hidden="true" />{{ t('settings.securitySettings.mfa.required') }}
      </div>
      <SearchSelect
        v-else
        :model-value="policy.mfa"
        :options="mfaOptions"
        :searchable="false"
        :clearable="false"
        full-width
        :disabled="disabled"
        :aria-busy="disabled ? 'true' : undefined"
        :aria-label="t('settings.securitySettings.mfaAriaLabel', { subject, zone: label })"
        :aria-describedby="`${id}-hint`"
        @update:model-value="_handleMfa"
      />
      <p :id="`${id}-hint`" class="network-description">{{ t(enforcedMfa ? 'settings.securitySettings.mfa.enforced' : `settings.securitySettings.mfaHelp.${policy.mfa}`) }}</p>
    </div>
    <p v-else class="network-description blocked-help">{{ t('settings.securitySettings.zones.blockedHelp') }}</p>
  </div>
</template>

<style scoped>
.network-policy { display: grid; gap: .875rem; padding: 1rem 0; border-top: 1px solid var(--admin-border); min-width: 0; }
.network-policy:first-child { border-top: 0; }
.network-identity, .network-mfa { min-width: 0; }
.network-heading { display: flex; justify-content: space-between; align-items: center; flex-wrap: wrap; gap: .625rem; }
.network-name { display: flex; align-items: center; gap: .4rem; color: var(--admin-fg); font-size: .8125rem; font-weight: 600; }
.network-access { display: flex; align-items: center; gap: .5rem; font-size: .75rem; color: var(--admin-muted); cursor: pointer; }
.network-description { color: var(--admin-muted); font-size: .75rem; line-height: 1.5; margin-top: .375rem; overflow-wrap: anywhere; }
.mfa-label { display: block; font-size: .75rem; color: var(--admin-fg); margin-bottom: .375rem; }
.enforced-mfa { display: flex; align-items: center; gap: .4rem; min-height: 2rem; font-size: .8125rem; color: var(--admin-fg); }
.blocked-help { align-self: center; }
@container security (min-width: 560px) {
  .network-policy { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 1.5rem; }
}
</style>
