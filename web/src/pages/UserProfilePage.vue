<script setup lang="ts">
import { computed, watch, onMounted } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useUiDates } from '@/composables/useUiDates'
import { useUserProfile } from '@/composables/useUserProfile'

const route  = useRoute()
const router = useRouter()
const { t }  = useI18n()
const { date } = useUiDates()

const identityRef = computed(() => decodeURIComponent(route.params.identity as string))
const { profile, error, notFound, refresh } = useUserProfile(identityRef)

onMounted(() => { refresh() })
watch(identityRef, () => { refresh() })

const initials = computed<string>(() => {
  const name = profile.value?.display_name || profile.value?.identity || '??'
  return name.slice(0, 2).toUpperCase()
})

function memberSinceLabel(unix: number | null | undefined): string {
  if (!unix) return ''
  return date(unix)
}

function lastSeenLabel(unix: number): string {
  if (!unix) return ''
  return date(unix)
}

function gotoPost(p: { space: string; category: string; slug: string }) {
  router.push(`/write/${p.space}/${p.category}/${p.slug}`)
}
</script>

<template>
  <div class="user-profile-page">
    <div v-if="notFound" class="not-found" data-testid="user-profile-not-found">
      {{ t('profile.userProfile.notFound') }}
    </div>

    <div v-else-if="error" class="profile-state error" data-testid="user-profile-error">
      {{ error }}
    </div>

    <div v-else-if="profile" class="profile-content">
      <header class="profile-header">
        <div class="avatar" :aria-label="profile.display_name">{{ initials }}</div>
        <div class="identity-block">
          <h1 class="display-name">{{ profile.display_name }}</h1>
          <div class="identity-string">{{ profile.identity }}</div>
          <div class="meta">
            <span v-if="profile.is_local">{{ t('profile.userProfile.localUser') }}</span>
            <span v-else>
              {{ t('profile.userProfile.externalContributor') }},
              {{ t('profile.userProfile.notLocalAccount') }}
            </span>
            <span v-if="profile.is_local && profile.member_since">
              {{ t('profile.userProfile.memberSince') }} {{ memberSinceLabel(profile.member_since) }}
            </span>
          </div>
        </div>
      </header>

      <section class="contributions-section">
        <h2 class="section-title">
          {{ t('profile.userProfile.contributionsHeading') }}
          <span class="count">({{ profile.posts_contributed.length }})</span>
        </h2>
        <ul class="contributions-list">
          <li v-for="p in profile.posts_contributed"
              :key="`${p.space}/${p.category}/${p.slug}`"
              class="contribution-row"
              :data-testid="`user-profile-contribution-${p.slug}`"
              @click="gotoPost(p)">
            <div class="post-title">{{ p.title }}</div>
            <div class="post-path">{{ p.space }} / {{ p.category }} / {{ p.slug }}</div>
            <div class="post-meta">
              {{ t('profile.userProfile.edited') }} {{ lastSeenLabel(p.last_seen) }},
              {{ p.edit_count }} {{ t('profile.userProfile.edits') }}
            </div>
          </li>
        </ul>
      </section>
    </div>

    <div v-else class="profile-state" data-testid="user-profile-loading">
      {{ t('common.loading') }}
    </div>
  </div>
</template>

<style scoped>
.user-profile-page { max-width: 720px; margin: 0 auto; padding: 24px; }
.not-found { padding: 32px; text-align: center; color: var(--admin-muted); }
.profile-state { padding: 32px; text-align: center; color: var(--admin-muted); }
.profile-state.error { color: var(--admin-danger-text); }
.profile-header { display: flex; gap: 16px; align-items: center; margin-bottom: 24px; }
.avatar {
  width: 64px; height: 64px; border-radius: 50%;
  background: var(--admin-accent-soft); color: var(--admin-accent-text);
  display: flex; align-items: center; justify-content: center;
  font-size: 22px; font-weight: 600;
}
.display-name { margin: 0; font-size: 1.5em; }
.identity-string { font-family: ui-monospace, monospace; font-size: 0.9em; color: var(--admin-muted); }
.meta { display: flex; flex-wrap: wrap; column-gap: 12px; font-size: 0.85em; color: var(--admin-muted); margin-top: 4px; }
.section-title { font-size: 1.1em; margin-top: 24px; margin-bottom: 12px; }
.count { color: var(--admin-muted); font-weight: normal; margin-left: 4px; }
.contributions-list { list-style: none; padding: 0; margin: 0; }
.contribution-row {
  padding: 10px 12px; border: 1px solid var(--admin-border); border-radius: 4px;
  margin-bottom: 6px; cursor: pointer;
}
.contribution-row:hover { background: var(--admin-accent-soft); }
.post-title { font-weight: 600; }
.post-path { font-family: ui-monospace, monospace; font-size: 0.8em; color: var(--admin-muted); margin-top: 2px; }
.post-meta { font-size: 0.8em; color: var(--admin-muted); margin-top: 4px; }
</style>
