<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import {
  startPasskeyAuthentication,
  finishPasskeyAuthentication,
  login as loginPassword,
} from '../api/client'
import { startAuthentication } from '@simplewebauthn/browser'
import { useAuth } from '../composables/useAuth'

const router = useRouter()
const { loadUser } = useAuth()

const username = ref('')
const password = ref('')
const error    = ref('')
const loading  = ref(false)

async function onPasskeyLogin() {
  error.value   = ''
  loading.value = true
  try {
    const { state_id, options } = await startPasskeyAuthentication()
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const credential = await startAuthentication({ optionsJSON: options as any })
    const resp = await finishPasskeyAuthentication(state_id, credential)
    localStorage.setItem('sakka_token', resp.token)
    await loadUser()
    await router.push('/')
  } catch (e: unknown) {
    // WebAuthn cancellation is not an error worth reporting.
    const msg = e instanceof Error ? e.message : String(e)
    if (!msg.toLowerCase().includes('cancel') && !msg.toLowerCase().includes('abort')) {
      error.value = msg || 'Passkey authentication failed'
    }
  } finally {
    loading.value = false
  }
}

async function onPasswordLogin() {
  error.value   = ''
  loading.value = true
  try {
    const resp = await loginPassword(username.value.trim(), password.value)
    localStorage.setItem('sakka_token', resp.token)
    await loadUser()
    await router.push('/')
  } catch (e: unknown) {
    error.value = e instanceof Error ? e.message : 'Login failed'
  } finally {
    loading.value = false
  }
}
</script>

<template>
  <div class="min-h-screen bg-[#f4f5f7] flex items-center justify-center p-4">
    <div class="w-full max-w-sm">
      <!-- Logo / brand -->
      <div class="text-center mb-8">
        <div class="inline-flex items-center gap-2 text-2xl font-bold text-[#1a1a2e]">
          <span class="w-3 h-3 rounded-full bg-indigo-500 inline-block"></span>
          Sakka
        </div>
        <p class="text-sm text-gray-500 mt-1">Sign in to continue</p>
      </div>

      <div class="bg-white rounded-xl shadow-sm border border-gray-200 p-6 space-y-4">
        <!-- Error banner -->
        <div
          v-if="error"
          class="text-sm text-red-700 bg-red-50 border border-red-200 rounded-lg px-3 py-2"
        >
          {{ error }}
        </div>

        <!-- Passkey button -->
        <button
          class="w-full flex items-center justify-center gap-2.5 py-2.5 px-4 rounded-lg border-2 border-indigo-500 text-indigo-600 font-medium text-sm hover:bg-indigo-50 transition-colors disabled:opacity-50"
          :disabled="loading"
          @click="onPasskeyLogin"
        >
          <div class="i-carbon-fingerprint text-xl"></div>
          Sign in with passkey
        </button>

        <!-- Divider -->
        <div class="flex items-center gap-3">
          <div class="flex-1 h-px bg-gray-200"></div>
          <span class="text-xs text-gray-400">or</span>
          <div class="flex-1 h-px bg-gray-200"></div>
        </div>

        <!-- Password form -->
        <form class="space-y-3" @submit.prevent="onPasswordLogin">
          <div>
            <label class="block text-sm font-medium text-gray-700 mb-1" for="username">
              Username
            </label>
            <input
              id="username"
              v-model="username"
              type="text"
              autocomplete="username"
              required
              class="w-full px-3 py-2 text-sm border border-gray-300 rounded-lg focus:outline-none focus:ring-2 focus:ring-indigo-400 focus:border-transparent"
              :disabled="loading"
            />
          </div>
          <div>
            <label class="block text-sm font-medium text-gray-700 mb-1" for="password">
              Password
            </label>
            <input
              id="password"
              v-model="password"
              type="password"
              autocomplete="current-password"
              required
              class="w-full px-3 py-2 text-sm border border-gray-300 rounded-lg focus:outline-none focus:ring-2 focus:ring-indigo-400 focus:border-transparent"
              :disabled="loading"
            />
          </div>
          <button
            type="submit"
            class="w-full py-2.5 px-4 rounded-lg bg-indigo-600 text-white font-medium text-sm hover:bg-indigo-700 transition-colors disabled:opacity-50"
            :disabled="loading"
          >
            {{ loading ? 'Signing in…' : 'Sign in' }}
          </button>
        </form>
      </div>
    </div>
  </div>
</template>
