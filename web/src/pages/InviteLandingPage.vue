<script setup lang="ts">
import { ref, onMounted, computed } from 'vue'
import { useRoute } from 'vue-router'
import { getPublicInvitation, getInviteTheme } from '@/api/client'
import type { AuthTheme, AuthBgEffect } from '@/api/client'
import type { PublicInvitation } from '@/api/types'
import { toErrorMessage } from '@/utils/error'
import { VALID_EFFECTS } from '@/composables/useThemeEffect'
import AuthShell from '@/components/auth/AuthShell.vue'

const route = useRoute()
const token = route.params.token as string

const invitation = ref<PublicInvitation | null>(null)
const pageTheme = ref<AuthTheme | null>(null)
const error = ref('')
const loading = ref(true)

const ROLE_PERMS: Record<string, string[]> = {
  admin:     ['Full site administration', 'Manage users and invitations', 'Create, edit, and delete all content'],
  moderator: ['Manage content across all spaces', 'Moderate comments and submissions', 'Upload media files'],
  editor:    ['Create and edit posts in all spaces', 'Manage categories', 'Upload media files'],
  author:    ['Create and edit own posts', 'Upload media files'],
  viewer:    ['Read protected content'],
}

const perms = computed(() =>
  invitation.value ? (ROLE_PERMS[invitation.value.role] ?? []) : [],
)

const timeLeft = computed(() => {
  if (!invitation.value) return ''
  const now = Math.floor(Date.now() / 1000)
  const diff = invitation.value.expires_at - now
  if (diff <= 0) return 'Expired'
  const days = Math.floor(diff / 86400)
  const hours = Math.floor((diff % 86400) / 3600)
  if (days > 0) return `Expires in ${days}d ${hours}h`
  const minutes = Math.floor((diff % 3600) / 60)
  return `Expires in ${hours}h ${minutes}m`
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
    error.value = toErrorMessage(e, 'Invitation not found or expired')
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
    <div v-if="loading" class="note">Loading invitation…</div>

    <!-- Error -->
    <template v-else-if="error">
      <div class="i-carbon-warning-alt text-4xl mx-auto" style="color: var(--accent); opacity: 0.5" />
      <div class="brand" style="margin-top: 0.5rem">Invalid invitation</div>
      <div class="note">{{ error }}</div>
    </template>

    <!-- Invitation -->
    <template v-else-if="invitation">
      <div class="note" style="margin-bottom: 1.25rem">You've been invited to join</div>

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
        <div class="role-label">You're invited as</div>
        <div class="role-badge">{{ invitation.role }}</div>
        <ul class="perms">
          <li v-for="perm in perms" :key="perm">
            <div class="i-carbon-checkmark shrink-0" style="font-size: 0.7rem; color: var(--accent)" />
            {{ perm }}
          </li>
        </ul>
      </div>

      <!-- Scope -->
      <div v-if="invitation.scope_type !== 'site' && invitation.scope_value" class="note" style="margin-bottom: 0.75rem">
        Access: <span style="color: var(--fg)">{{ invitation.scope_type }} / {{ invitation.scope_value }}</span>
      </div>

      <!-- CTA -->
      <a :href="registerUrl" class="btn btn-primary" style="text-decoration: none">Accept invitation</a>

      <div class="expiry">{{ timeLeft }}</div>
    </template>
  </AuthShell>
</template>
