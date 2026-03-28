<script setup lang="ts">
import { ref, onMounted, onBeforeUnmount, computed } from 'vue'
import { useRoute } from 'vue-router'
import { getPublicInvitation, getInviteTheme } from '@/api/client'
import type { PublicInvitation } from '@/api/types'
import { createEffect, type EffectInstance, type EffectName } from 'sakka-effects'
import { toErrorMessage } from '@/utils/error'

const route = useRoute()
const token = route.params.token as string

const invitation = ref<PublicInvitation | null>(null)
const error = ref('')
const loading = ref(true)
let effect: EffectInstance | null = null

const ROLE_PERMS: Record<string, string[]> = {
  admin:     ['Full site administration', 'Manage users and invitations', 'Create, edit, and delete all content'],
  moderator: ['Manage content across all spaces', 'Moderate comments and submissions', 'Upload media files'],
  editor:    ['Create and edit posts in all spaces', 'Manage categories', 'Upload media files'],
  author:    ['Create and edit own posts', 'Upload media files'],
  viewer:    ['Read protected content'],
}

const perms = computed(() =>
  invitation.value ? (ROLE_PERMS[invitation.value.role] ?? []) : []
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

const VALID_EFFECTS: string[] = ['topographic', 'camouflage', 'lava', 'prism', 'mondrian', 'grain', 'pappi', 'starfield', 'sky']

onMounted(async () => {
  // Restore clean /invite/ URL (main.ts rewrote it to /_kanri/invite/ for router matching)
  if (window.location.pathname.startsWith('/_kanri/invite/')) {
    window.history.replaceState(null, '', `/invite/${token}${window.location.search}`)
  }

  try {
    // Fetch invitation data and page theme in parallel
    const [inv, pageTheme] = await Promise.all([
      getPublicInvitation(token),
      getInviteTheme().catch(() => null),
    ])
    invitation.value = inv

    // Priority: per-invitation theme > page bg effect > nothing
    const invTheme = inv.theme
    if (invTheme && VALID_EFFECTS.includes(invTheme)) {
      effect = createEffect(invTheme as EffectName, { canvas: '#effect-canvas' } as any)
      effect.start()
    } else if (pageTheme && typeof pageTheme.effect === 'string' && VALID_EFFECTS.includes(pageTheme.effect)) {
      effect = createEffect(pageTheme.effect as EffectName, { canvas: '#effect-canvas', ...pageTheme } as any)
      effect.start()
    }
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Invitation not found or expired')
  } finally {
    loading.value = false
  }
})

onBeforeUnmount(() => {
  effect?.destroy()
})
</script>

<template>
  <div class="invite-page">
    <canvas id="effect-canvas" class="fixed inset-0 w-full h-full z-0" />

    <!-- Loading -->
    <div v-if="loading" class="invite-card">
      <div class="text-sm text-white/40">Loading invitation...</div>
    </div>

    <!-- Error -->
    <div v-else-if="error" class="invite-card">
      <div class="text-4xl mb-4 opacity-30">⚠</div>
      <div class="text-lg font-semibold mb-2">Invalid Invitation</div>
      <div class="text-sm text-white/40">{{ error }}</div>
    </div>

    <!-- Invitation card -->
    <div v-else-if="invitation" class="invite-card">
      <div class="text-xs text-white/40 mb-6">You've been invited to join</div>

      <!-- Site identity -->
      <div class="w-18 h-18 rounded-xl bg-white/5 ring-1 ring-white/10 mx-auto mb-4 flex items-center justify-center text-3xl font-bold text-white/70">
        {{ invitation.site_title?.charAt(0)?.toUpperCase() || 'S' }}
      </div>
      <div class="text-xl font-bold mb-1">{{ invitation.site_title || 'Sakka' }}</div>
      <div v-if="invitation.site_description" class="text-sm text-white/40 mb-6 leading-relaxed">{{ invitation.site_description }}</div>

      <!-- Custom message -->
      <div v-if="invitation.message" class="text-sm text-white/50 italic mb-6 px-4 border-l-2 border-white/10">
        "{{ invitation.message }}"
      </div>

      <!-- Role -->
      <div class="bg-white/3 ring-1 ring-white/6 p-4 mb-6 text-left">
        <div class="text-[10px] uppercase tracking-widest text-white/30 mb-2">You're invited as</div>
        <div class="inline-flex px-2 py-0.5 text-xs font-semibold uppercase bg-white/8 ring-1 ring-white/10 text-white/60 mb-3">
          {{ invitation.role }}
        </div>
        <ul class="space-y-1.5">
          <li v-for="perm in perms" :key="perm" class="text-xs text-white/40 flex items-center gap-2">
            <div class="i-carbon-checkmark text-[10px] text-white/40 shrink-0" />
            {{ perm }}
          </li>
        </ul>
      </div>

      <!-- Scope -->
      <div v-if="invitation.scope_type !== 'site' && invitation.scope_value" class="text-xs text-white/30 mb-4">
        Access: <span class="text-white/50">{{ invitation.scope_type }} / {{ invitation.scope_value }}</span>
      </div>

      <!-- CTA -->
      <a
        :href="registerUrl"
        class="block w-full py-3 text-center text-base font-semibold text-white ring-1 ring-white/15 bg-white/6 hover:bg-white/12 transition-colors no-underline"
      >
        Accept Invitation
      </a>

      <div class="text-xs text-white/20 mt-3">{{ timeLeft }}</div>
    </div>
  </div>
</template>

<style scoped>
.invite-page {
  font-family: 'Inter', ui-sans-serif, system-ui, sans-serif;
  background: #0a0a0a;
  color: #fff;
  min-height: 100vh;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
}

.invite-card {
  position: relative;
  z-index: 2;
  width: 420px;
  max-width: 90vw;
  background: rgba(10, 10, 10, 0.8);
  backdrop-filter: blur(20px);
  border: 1px solid rgba(255, 255, 255, 0.06);
  padding: 2.5rem 2rem;
  text-align: center;
}
</style>
