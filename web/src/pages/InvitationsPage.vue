<script setup lang="ts">
import { ref, computed } from 'vue'
import { toErrorMessage } from '@/utils/error'
import { listInvitations, createInvitation, revokeInvitation } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import type { InvitationEntry, CreateInvitationResponse } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'

const invitations = ref<InvitationEntry[]>([])
const actionError = ref('')

// New invitation form
const newEmail   = ref('')
const newRole    = ref('author')
const creating   = ref(false)
const created    = ref<CreateInvitationResponse & { url: string } | null>(null)

const { loading, error: loadError } = usePageLoad(async () => {
  invitations.value = await listInvitations()
})

async function handleCreate() {
  actionError.value = ''
  creating.value = true
  created.value = null
  try {
    const resp = await createInvitation(newEmail.value.trim() || undefined, newRole.value)
    const url = `${window.location.origin}/_kanri/register?token=${encodeURIComponent(resp.token)}`
    created.value = { ...resp, url }
    invitations.value = await listInvitations()
    newEmail.value = ''
    newRole.value = 'author'
  } catch (e: unknown) {
    actionError.value = toErrorMessage(e, 'Failed to create invitation')
  } finally {
    creating.value = false
  }
}

async function handleRevoke(tokenHash: string) {
  actionError.value = ''
  try {
    await revokeInvitation(tokenHash)
    invitations.value = invitations.value.filter(i => i.token_hash !== tokenHash)
  } catch (e: unknown) {
    actionError.value = toErrorMessage(e, 'Failed to revoke invitation')
  }
}

function isPending(inv: InvitationEntry) {
  return inv.used_at == null && inv.expires_at * 1000 > Date.now()
}

function formatDate(ts: number) {
  return new Date(ts * 1000).toLocaleDateString(undefined, { dateStyle: 'medium' })
}

const pendingCount = computed(() => invitations.value.filter(isPending).length)
</script>

<template>
  <PageHeader title="Invitations" subtitle="Create one-time links to invite people to register on this instance." />

  <div class="flex-1 overflow-y-auto p-8">
    <div class="max-w-2xl">
      <ErrorBanner v-if="loadError" :message="loadError" />
      <LoadingPlaceholder v-if="loading" />

      <template v-else>
        <!-- Create form -->
        <div class="bg-white border border-gray-200 rounded-xl p-5 space-y-4">
          <h3 class="text-sm font-semibold text-gray-800">New invitation</h3>

          <ErrorBanner v-if="actionError" :message="actionError" />

          <!-- Created link banner -->
          <div
            v-if="created"
            class="bg-green-50 border border-green-200 rounded-lg p-3 space-y-2"
          >
            <p class="text-sm font-medium text-green-800">Invitation created — share this link:</p>
            <div class="flex items-center gap-2">
              <code class="flex-1 text-xs bg-white border border-green-200 rounded px-2 py-1.5 text-gray-700 select-all overflow-x-auto">{{ created.url }}</code>
              <button
                class="shrink-0 text-xs px-2 py-1.5 rounded border border-green-300 text-green-700 hover:bg-green-100 transition-colors"
                @click="navigator.clipboard.writeText(created!.url)"
              >
                Copy
              </button>
            </div>
            <p class="text-xs text-green-600">Expires {{ formatDate(created.expires_at) }}</p>
          </div>

          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="block text-xs font-medium text-gray-600 mb-1">Email (optional)</label>
              <input
                v-model="newEmail"
                type="email"
                placeholder="user@example.com"
                class="input-base"
                :disabled="creating"
              />
            </div>
            <div>
              <label class="block text-xs font-medium text-gray-600 mb-1">Role</label>
              <select
                v-model="newRole"
                class="input-base bg-white"
                :disabled="creating"
              >
                <option value="author">Author</option>
                <option value="editor">Editor</option>
                <option value="admin">Admin</option>
              </select>
            </div>
          </div>

          <button
            class="btn-primary"
            :disabled="creating"
            @click="handleCreate"
          >
            {{ creating ? 'Creating…' : 'Create invitation' }}
          </button>
        </div>

        <!-- Invitation list -->
        <div v-if="invitations.length > 0" class="mt-6 bg-white border border-gray-200 rounded-xl overflow-hidden">
          <div class="px-5 py-3 border-b border-gray-100 flex items-center justify-between">
            <h3 class="text-sm font-semibold text-gray-800">All invitations</h3>
            <span v-if="pendingCount > 0" class="text-xs text-gray-500">{{ pendingCount }} pending</span>
          </div>
          <ul class="divide-y divide-gray-100">
            <li
              v-for="inv in invitations"
              :key="inv.token_hash"
              class="px-5 py-3 flex items-center gap-3"
            >
              <div class="flex-1 min-w-0">
                <div class="flex items-center gap-2">
                  <span class="text-sm font-medium text-gray-800 truncate">
                    {{ inv.email ?? '(no email)' }}
                  </span>
                  <span class="text-xs px-1.5 py-0.5 rounded bg-gray-100 text-gray-600">{{ inv.role }}</span>
                  <span v-if="inv.used_at" class="text-xs px-1.5 py-0.5 rounded bg-green-100 text-green-700">used</span>
                  <span v-else-if="inv.expires_at * 1000 < Date.now()" class="text-xs px-1.5 py-0.5 rounded bg-red-100 text-red-600">expired</span>
                  <span v-else class="text-xs px-1.5 py-0.5 rounded bg-blue-100 text-blue-700">pending</span>
                </div>
                <p class="text-xs text-gray-400 mt-0.5">
                  Created {{ formatDate(inv.created_at) }} · Expires {{ formatDate(inv.expires_at) }}
                  <template v-if="inv.used_at"> · Used {{ formatDate(inv.used_at) }}</template>
                </p>
              </div>
              <button
                v-if="isPending(inv)"
                class="btn-danger shrink-0"
                @click="handleRevoke(inv.token_hash)"
              >
                Revoke
              </button>
            </li>
          </ul>
        </div>

        <p v-else class="text-sm text-gray-400 text-center py-4 mt-6">No invitations yet.</p>
      </template>
    </div>
  </div>
</template>
