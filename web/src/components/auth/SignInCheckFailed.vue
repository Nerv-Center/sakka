<script setup lang="ts">
/**
 * Shown in place of a page that the router opened while the server could not
 * say who is signed in (a 5xx or 429 from /api/auth/me, or no answer). A
 * signed-in session is not ended by such an answer, so this offers Try again
 * instead of the sign-in form.
 */
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import AuthShell from '@/components/auth/AuthShell.vue'
import { getLoginTheme, type AuthTheme } from '@/api/client'
import { useAuth } from '@/composables/useAuth'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const { checkFailure } = useAuth()

const authTheme = ref<AuthTheme | null>(null)
const checking = ref(false)

const message = computed(() => {
  const failure = checkFailure.value
  if (!failure) return ''
  if (failure.kind === 'network') return t('pages.loginPage.checkFailedNoConnection')
  if (failure.kind === 'unreadable') return t('pages.loginPage.checkFailedUnreadable')
  return failure.error
    ? t('pages.loginPage.checkFailedServer', { status: failure.status, error: failure.error })
    : t('pages.loginPage.checkFailedStatus', { status: failure.status })
})

onMounted(async () => {
  try {
    authTheme.value = await getLoginTheme()
  } catch { /* AuthShell's default tokens */ }
})

// Opens the same page again, so the router's guard asks who is signed in: a
// user opens the page, a 401 goes to the sign-in page, and another failure
// keeps this card with the new error.
async function retry() {
  checking.value = true
  try {
    await router.replace({ path: route.path, query: route.query, hash: route.hash, force: true })
  } finally {
    checking.value = false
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
    <div class="subtitle">{{ t('pages.loginPage.checkFailed') }}</div>

    <div v-if="message" class="auth-error">{{ message }}</div>

    <button type="button" class="btn btn-primary" :disabled="checking" @click="retry">
      {{ checking ? t('pages.loginPage.checking') : t('pages.loginPage.tryAgain') }}
    </button>
  </AuthShell>
</template>
