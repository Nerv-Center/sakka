<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { useRouter, useRoute } from 'vue-router'
import { register, getLoginTheme } from '@/api/client'
import type { AuthTheme } from '@/api/client'
import { useAuth } from '@/composables/useAuth'
import { toErrorMessage } from '@/utils/error'
import AuthShell from '@/components/auth/AuthShell.vue'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()

const router = useRouter()
const route  = useRoute()
const { loadUser } = useAuth()

const username = ref('')
const password = ref('')
const error    = ref('')
const loading  = ref(false)

const token = ref<string | null>(null)
const authTheme = ref<AuthTheme | null>(null)

onMounted(async () => {
  token.value = route.query.token as string | null ?? null
  try {
    authTheme.value = await getLoginTheme()
  } catch { /* non-critical — falls back to AuthShell defaults */ }
})

async function onRegister() {
  error.value = ''
  loading.value = true
  try {
    await register(username.value.trim(), password.value, token.value!)
    await loadUser()
    await router.push('/')
  } catch (e: unknown) {
    error.value = toErrorMessage(e, t('pages.registerPage.registrationFailed'))
  } finally {
    loading.value = false
  }
}
</script>

<template>
  <AuthShell
    :card-style="authTheme?.cardStyle"
    :tokens="authTheme?.tokens"
    :effect="authTheme?.effect ?? null"
  >
    <div class="logo" aria-hidden="true">さ</div>
    <div class="brand">Sakka</div>
    <div class="subtitle">{{ t('pages.registerPage.subtitle') }}</div>

    <!-- No invitation token -->
    <template v-if="!token">
      <div class="role-section" style="text-align: center">
        <div class="i-carbon-warning block text-3xl mx-auto" style="color: var(--accent)" />
        <p class="note" style="margin-top: 0.5rem; color: var(--fg); font-weight: 500">{{ t('pages.registerPage.invitationRequired') }}</p>
        <p class="note" style="margin-top: 0.25rem">
          {{ t('pages.registerPage.invitationNote') }}
        </p>
      </div>
    </template>

    <!-- Registration form -->
    <template v-else>
      <div v-if="error" class="auth-error">{{ error }}</div>

      <form @submit.prevent="onRegister">
        <div class="field">
          <label for="reg-username">{{ t('pages.registerPage.username') }}</label>
          <input
            id="reg-username"
            v-model="username"
            type="text"
            autocomplete="username"
            required
            :disabled="loading"
          />
        </div>
        <div class="field">
          <label for="reg-password">{{ t('pages.registerPage.password') }}</label>
          <input
            id="reg-password"
            v-model="password"
            type="password"
            autocomplete="new-password"
            required
            :disabled="loading"
          />
        </div>
        <button type="submit" class="btn btn-primary" :disabled="loading">
          {{ loading ? t('pages.registerPage.creatingAccount') : t('pages.registerPage.createAccount') }}
        </button>
      </form>

      <p class="note" style="margin-top: 0.85rem">
        {{ t('pages.registerPage.alreadyHaveAccount') }}
        <RouterLink to="/login" class="link">{{ t('pages.registerPage.signIn') }}</RouterLink>
      </p>
    </template>
  </AuthShell>
</template>
