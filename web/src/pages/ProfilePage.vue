<script setup lang="ts">
import { ref, onMounted } from 'vue'
import {
  listPasskeys,
  startPasskeyRegistration,
  finishPasskeyRegistration,
  deletePasskey,
} from '../api/client'
import { startRegistration } from '@simplewebauthn/browser'
import { useAuth } from '../composables/useAuth'
import type { PasskeyInfo } from '../api/types'

const { user } = useAuth()

const passkeys     = ref<PasskeyInfo[]>([])
const loadError    = ref('')
const actionError  = ref('')
const actionBusy   = ref(false)
const newKeyName   = ref('')
const showNameForm = ref(false)

async function fetchPasskeys() {
  try {
    passkeys.value = await listPasskeys()
  } catch (e: unknown) {
    loadError.value = e instanceof Error ? e.message : 'Failed to load passkeys'
  }
}

onMounted(fetchPasskeys)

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
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const credential = await startRegistration({ optionsJSON: options as any })
    const info = await finishPasskeyRegistration(state_id, name, credential)
    passkeys.value.push(info)
    newKeyName.value   = ''
    showNameForm.value = false
  } catch (e: unknown) {
    const msg = e instanceof Error ? e.message : String(e)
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
    actionError.value = e instanceof Error ? e.message : 'Delete failed'
  } finally {
    actionBusy.value = false
  }
}
</script>

<template>
  <div class="p-8 max-w-2xl">
    <h1 class="text-xl font-semibold text-gray-800 mb-6">Profile</h1>

    <!-- User info -->
    <section class="bg-white rounded-xl border border-gray-200 p-5 mb-6">
      <h2 class="text-sm font-semibold text-gray-700 uppercase tracking-wide mb-3">Account</h2>
      <div class="space-y-1 text-sm text-gray-600">
        <div class="flex gap-2">
          <span class="text-gray-400 w-28">Username</span>
          <span class="font-mono">{{ user?.username }}</span>
        </div>
        <div class="flex gap-2">
          <span class="text-gray-400 w-28">Role</span>
          <span>{{ user?.role }}</span>
        </div>
        <div v-if="user?.display_name" class="flex gap-2">
          <span class="text-gray-400 w-28">Display name</span>
          <span>{{ user.display_name }}</span>
        </div>
      </div>
    </section>

    <!-- Passkeys -->
    <section class="bg-white rounded-xl border border-gray-200 p-5">
      <div class="flex items-center justify-between mb-4">
        <h2 class="text-sm font-semibold text-gray-700 uppercase tracking-wide">Passkeys</h2>
        <button
          class="flex items-center gap-1.5 text-sm text-indigo-600 hover:text-indigo-800 transition-colors"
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
          class="flex-1 px-3 py-2 text-sm border border-gray-300 rounded-lg focus:outline-none focus:ring-2 focus:ring-indigo-400"
          :disabled="actionBusy"
        />
        <button
          type="submit"
          class="px-4 py-2 text-sm bg-indigo-600 text-white rounded-lg hover:bg-indigo-700 transition-colors disabled:opacity-50"
          :disabled="actionBusy || !newKeyName.trim()"
        >
          Register
        </button>
        <button
          type="button"
          class="px-4 py-2 text-sm text-gray-600 border border-gray-300 rounded-lg hover:bg-gray-50 transition-colors"
          @click="showNameForm = false; newKeyName = ''"
        >
          Cancel
        </button>
      </form>

      <!-- Passkey list -->
      <div v-if="passkeys.length === 0 && !loadError" class="text-sm text-gray-400 py-4 text-center">
        No passkeys registered yet.
      </div>
      <ul class="divide-y divide-gray-100">
        <li
          v-for="pk in passkeys"
          :key="pk.id"
          class="flex items-center gap-3 py-3"
        >
          <div class="i-carbon-fingerprint text-xl text-gray-400 shrink-0"></div>
          <div class="flex-1 min-w-0">
            <div class="text-sm font-medium text-gray-800 truncate">{{ pk.name }}</div>
            <div class="text-xs text-gray-400">
              Added {{ formatDate(pk.created_at) }}
              <template v-if="pk.last_used_at">
                · Last used {{ formatDate(pk.last_used_at) }}
              </template>
            </div>
          </div>
          <button
            class="text-sm text-red-500 hover:text-red-700 transition-colors disabled:opacity-50"
            :disabled="actionBusy"
            @click="onDelete(pk.id)"
          >
            Remove
          </button>
        </li>
      </ul>
    </section>
  </div>
</template>
