<script setup lang="ts">
import { ref, onMounted, onBeforeUnmount, nextTick } from 'vue'
import { useRouter, useRoute } from 'vue-router'
import { register, getLoginTheme } from '@/api/client'
import { useAuth } from '@/composables/useAuth'
import { setToken } from '@/utils/auth'
import { toErrorMessage } from '@/utils/error'
import { createEffect, type EffectInstance, type EffectName } from 'sakka-effects'

const router = useRouter()
const route  = useRoute()
const { loadUser } = useAuth()

const username = ref('')
const password = ref('')
const error    = ref('')
const loading  = ref(false)

const token = ref<string | null>(null)

// Background effect (same as login page)
let bgEffect: EffectInstance | null = null
const hasEffect = ref(false)
const VALID_EFFECTS = ['topographic', 'camouflage', 'lava', 'prism', 'mondrian', 'grain', 'pappi', 'starfield', 'sky']

onBeforeUnmount(() => { bgEffect?.destroy() })

onMounted(async () => {
  token.value = route.query.token as string | null ?? null

  try {
    const theme = await getLoginTheme()
    if (theme && typeof theme.effect === 'string' && VALID_EFFECTS.includes(theme.effect)) {
      hasEffect.value = true
      await nextTick()
      bgEffect = createEffect(theme.effect as EffectName, { canvas: '#register-bg', ...theme } as any)
      bgEffect.start()
    }
  } catch { /* non-critical */ }
})
</script>

<template>
  <div class="min-h-screen flex items-center justify-center p-4" :class="hasEffect ? 'bg-[#0a0a0a]' : 'bg-[#f4f5f7]'">
    <canvas v-if="hasEffect" id="register-bg" class="fixed inset-0 w-full h-full z-0" />
    <div class="w-full max-w-sm" :class="hasEffect ? 'relative z-10' : ''"
    >
      <!-- Logo / brand -->
      <div class="text-center mb-8">
        <div class="inline-flex items-center gap-2 text-2xl font-bold text-[#1a1a2e]">
          <span class="w-3 h-3 rounded-full bg-indigo-500 inline-block"></span>
          Sakka
        </div>
        <p class="text-sm text-gray-500 mt-1">Create your account</p>
      </div>

      <!-- No invitation token -->
      <div
        v-if="!token"
        class="bg-white rounded-xl shadow-sm border border-amber-200 p-6 text-center space-y-2"
      >
        <div class="i-carbon-warning text-3xl text-amber-500 mx-auto"></div>
        <p class="font-medium text-gray-800">Invitation required</p>
        <p class="text-sm text-gray-500">
          You need an invitation link to register on this instance.
        </p>
      </div>

      <!-- Registration form -->
      <div
        v-else
        class="bg-white rounded-xl shadow-sm border border-gray-200 p-6 space-y-4"
      >
        <!-- Error banner -->
        <div
          v-if="error"
          class="text-sm text-red-700 bg-red-50 border border-red-200 rounded-lg px-3 py-2"
        >
          {{ error }}
        </div>

        <form
          class="space-y-3"
          @submit.prevent="async () => {
            error = ''
            loading = true
            try {
              const resp = await register(username.trim(), password, token!)
              setToken(resp.token)
              await loadUser()
              await router.push('/')
            } catch (e: unknown) {
              error = toErrorMessage(e, 'Registration failed')
            } finally {
              loading = false
            }
          }"
        >
          <div>
            <label class="block text-sm font-medium text-gray-700 mb-1" for="reg-username">
              Username
            </label>
            <input
              id="reg-username"
              v-model="username"
              type="text"
              autocomplete="username"
              required
              class="input-base"
              :disabled="loading"
            />
          </div>
          <div>
            <label class="block text-sm font-medium text-gray-700 mb-1" for="reg-password">
              Password
            </label>
            <input
              id="reg-password"
              v-model="password"
              type="password"
              autocomplete="new-password"
              required
              class="input-base"
              :disabled="loading"
            />
          </div>
          <button
            type="submit"
            class="btn-primary w-full"
            :disabled="loading"
          >
            {{ loading ? 'Creating account…' : 'Create account' }}
          </button>
        </form>

        <p class="text-center text-xs text-gray-400">
          Already have an account?
          <RouterLink to="/login" class="text-indigo-600 hover:underline">Sign in</RouterLink>
        </p>
      </div>
    </div>
  </div>
</template>
