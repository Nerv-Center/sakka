<script setup lang="ts">
import { ref, onMounted, computed } from 'vue'
import { useRoute } from 'vue-router'
import { getPublicInvitation, getInviteTheme } from '@/api/client'
import type { AuthTheme, AuthBgEffect } from '@/api/client'
import type { PublicInvitation } from '@/api/types'
import { toErrorMessage } from '@/utils/error'
import { VALID_EFFECTS } from '@/composables/useThemeEffect'
import AuthShell from '@/components/auth/AuthShell.vue'
import { useI18n } from 'vue-i18n'
import { useRoleLabel } from '@/composables/useRoleLabel'

const { t } = useI18n()
const roleLabel = useRoleLabel()

const route = useRoute()
const token = route.params.token as string

const invitation = ref<PublicInvitation | null>(null)
const pageTheme = ref<AuthTheme | null>(null)
const error = ref('')
const loading = ref(true)

// System tier is binary (admin / user) after the 5→2-tier migration; the
// invitation's `role` is one of these. Per-space access (if the invite is
// space-scoped) is shown separately via scope_type / scope_value.
const rolePerms = computed<Record<string, string[]>>(() => ({
  admin: [
    t('pages.inviteLandingPage.perms.adminFull'),
    t('pages.inviteLandingPage.perms.adminManage'),
    t('pages.inviteLandingPage.perms.adminContent'),
  ],
  user: [
    t('pages.inviteLandingPage.perms.userRead'),
    t('pages.inviteLandingPage.perms.userContribute'),
  ],
}))

const perms = computed(() =>
  invitation.value ? (rolePerms.value[invitation.value.role] ?? []) : [],
)

const timeLeft = computed(() => {
  if (!invitation.value) return ''
  const now = Math.floor(Date.now() / 1000)
  const diff = invitation.value.expires_at - now
  if (diff <= 0) return t('pages.inviteLandingPage.expired')
  const days = Math.floor(diff / 86400)
  const hours = Math.floor((diff % 86400) / 3600)
  if (days > 0) return t('pages.inviteLandingPage.expiresInDaysHours', { days, hours })
  const minutes = Math.floor((diff % 3600) / 60)
  return t('pages.inviteLandingPage.expiresInHoursMinutes', { hours, minutes })
})

const registerUrl = computed(() => `/_kanri/register?token=${encodeURIComponent(token)}`)

// Effect priority: a per-invitation effect override wins over the page's
// assigned-theme effect.
const effectConfig = computed<AuthBgEffect | null>(() => {
  const invEffect = invitation.value?.theme
  if (invEffect && VALID_EFFECTS.includes(invEffect)) return { effect: invEffect }
  return pageTheme.value?.effect ?? null
})

onMounted(async () => {
  // Restore clean /invite/ URL (main.ts rewrote it to /_kanri/invite/ for router matching)
  if (window.location.pathname.startsWith('/_kanri/invite/')) {
    window.history.replaceState(null, '', `/invite/${token}${window.location.search}`)
  }

  try {
    // Fetch invitation data and page theme in parallel
    const [inv, theme] = await Promise.all([
      getPublicInvitation(token),
      getInviteTheme().catch(() => null),
    ])
    invitation.value = inv
    pageTheme.value = theme
  } catch (e: unknown) {
    error.value = toErrorMessage(e, t('pages.inviteLandingPage.notFound'))
  } finally {
    loading.value = false
  }
})
</script>

<template>
  <AuthShell
    :card-style="pageTheme?.cardStyle"
    :tokens="pageTheme?.tokens"
    :effect="effectConfig"
  >
    <!-- Loading -->
    <div v-if="loading" class="note">{{ t('pages.inviteLandingPage.loading') }}</div>

    <!-- Error -->
    <template v-else-if="error">
      <div class="i-carbon-warning-alt block text-4xl mx-auto" style="color: var(--accent); opacity: 0.5" />
      <div class="brand" style="margin-top: 0.5rem">{{ t('pages.inviteLandingPage.invalidInvitation') }}</div>
      <div class="note">{{ error }}</div>
    </template>

    <!-- Invitation -->
    <template v-else-if="invitation">
      <div class="note" style="margin-bottom: 1.25rem">{{ t('pages.inviteLandingPage.youveBeenInvited') }}</div>

      <div class="logo">{{ invitation.site_title?.charAt(0)?.toUpperCase() || 'S' }}</div>
      <div class="brand">{{ invitation.site_title || 'Sakka' }}</div>
      <div v-if="invitation.site_description" class="subtitle">{{ invitation.site_description }}</div>

      <!-- Custom message -->
      <p
        v-if="invitation.message"
        class="note"
        style="font-style: italic; text-align: left; padding-left: 0.75rem; border-left: 2px solid var(--border); margin-bottom: 1.25rem"
      >
        "{{ invitation.message }}"
      </p>

      <!-- Role + permissions -->
      <div class="role-section">
        <div class="role-label">{{ t('pages.inviteLandingPage.youreInvitedAs') }}</div>
        <div class="role-badge">{{ roleLabel(invitation.role) }}</div>
        <ul class="perms">
          <li v-for="perm in perms" :key="perm">
            <div class="i-carbon-checkmark shrink-0" style="font-size: 0.7rem; color: var(--accent)" />
            {{ perm }}
          </li>
        </ul>
      </div>

      <!-- Scope -->
      <div v-if="invitation.scope_type !== 'site' && invitation.scope_value" class="note" style="margin-bottom: 0.75rem">
        {{ t('pages.inviteLandingPage.access') }}: <span style="color: var(--fg)">{{ invitation.scope_type }} / {{ invitation.scope_value }}</span>
      </div>

      <!-- CTA -->
      <a :href="registerUrl" class="btn btn-primary" style="text-decoration: none">{{ t('pages.inviteLandingPage.acceptInvitation') }}</a>

      <div class="expiry">{{ timeLeft }}</div>
    </template>
  </AuthShell>
</template>
