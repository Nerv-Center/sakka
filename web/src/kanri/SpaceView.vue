<script setup lang="ts">
import { ref, computed, watch, onMounted } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import type { SpaceInfo } from '@/api/types'
import { listSpaces, getMySpacePermission, type MySpacePermission } from '@/api/client'
import { useAuth } from '@/composables/useAuth'
import { spaceViewPath } from './shell-nav-map'
import SpaceInvestigationActivity from '@/pages/investigations/SpaceInvestigationActivity.vue'
import OverviewPanel from './panels/OverviewPanel.vue'
import PostsPanel from './panels/PostsPanel.vue'
import MediaPanel from './panels/MediaPanel.vue'
import WritePanel from './panels/WritePanel.vue'
import SettingsPanel from './panels/SettingsPanel.vue'
import CustomizePanel from './panels/CustomizePanel.vue'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import PortalSurface from './panels/PortalSurface.vue'
import SpacePagesSurface from './panels/SpacePagesSurface.vue'
import SpacePageSurface from './panels/SpacePageSurface.vue'
import SpaceNavigationSurface from './panels/SpaceNavigationSurface.vue'
import MembersSurface from './panels/MembersSurface.vue'
import InvitationsSurface from '@/components/invitations/InvitationsSurface.vue'
import SpaceMediaTagsSurface from './settings/SpaceMediaTagsSurface.vue'

const { t } = useI18n()
const { t: pageText } = usePageEditorI18n()
const route = useRoute()
const router = useRouter()
const { isAdmin } = useAuth()
const slug = computed(() => route.params.space as string)
const view = computed(() => (route.params.view as string) || 'overview')

const space = ref<SpaceInfo | null>(null)
const perm = ref<MySpacePermission | null>(null)
const loading = ref(true)

let loadSeq = 0
async function load() {
  const seq = ++loadSeq
  const currentSlug = slug.value
  loading.value = true
  try {
    const all = await listSpaces()
    if (seq !== loadSeq) return   // slug changed while we were awaiting
    space.value = all.find(s => s.slug === currentSlug) ?? null
    const p = space.value ? await getMySpacePermission(currentSlug).catch(() => null) : null
    if (seq !== loadSeq) return   // slug changed before the perm fetch resolved
    perm.value = p
  } finally {
    if (seq === loadSeq) loading.value = false
  }
}
onMounted(load)
watch(slug, load)

const instanceAuthority = computed(() => isAdmin.value && space.value?.visibility !== 'private')
const canWrite = computed(() => !!perm.value?.can_write || instanceAuthority.value)
const canCustomize = computed(() => perm.value?.can_customize === true)
const canManage = computed(() => perm.value?.role === 'space-admin' || instanceAuthority.value)

async function _handlePermissionDenied() {
  const currentSlug = slug.value
  const seq = ++loadSeq
  // Lock immediately, then refresh without remounting the editor or losing drafts.
  if (perm.value) perm.value = { ...perm.value, can_customize: false }
  const next = await getMySpacePermission(currentSlug).catch(() => null)
  if (seq === loadSeq && currentSlug === slug.value && next) perm.value = next
}

function goTab(id: string) { router.push(spaceViewPath(slug.value, id)) }
</script>

<template>
  <div v-if="loading" class="sv-state">{{ t('kanri.shell.spaceView.loading') }}</div>
  <div v-else-if="!space" class="sv-state">
    <p>{{ t('kanri.shell.spaceView.notFound') }}</p>
    <RouterLink to="/home" class="sv-home">{{ t('kanri.shell.spaceView.backHome') }}</RouterLink>
  </div>
  <template v-else>
    <!-- :key on the active space — a space change forces a clean remount, so a
         panel's mount-time fetch is correct by construction. This is the single
         place the space-reuse refetch lives; panels don't each need to watch
         their space prop (and a newly-added panel can't forget to). -->
    <SpaceInvestigationActivity v-if="view === 'activity' && perm?.role === 'space-admin'" :key="space.slug" :space="space.slug" />
    <div v-else-if="view === 'activity'" class="sv-state">Access denied</div>
    <OverviewPanel v-else-if="view === 'overview'" :key="space.slug" :space="space" :role="perm?.role ?? null" :can-write="canWrite" @open-tab="goTab" />
    <PostsPanel    v-else-if="view === 'posts'"    :key="space.slug" :scope="space" :can-write="canWrite" />
    <SpacePageSurface v-else-if="view === 'pages' && route.params.key && canManage" :key="`${space.slug}:${route.params.key}`" :scope="space" :page-key="String(route.params.key)" :can-customize="canCustomize" @permission-denied="_handlePermissionDenied" />
    <SpacePagesSurface v-else-if="view === 'pages' && canManage" :key="space.slug" :scope="space" :can-customize="canCustomize" @permission-denied="_handlePermissionDenied" />
    <SpaceNavigationSurface v-else-if="view === 'navigation' && canManage" :key="space.slug" :scope="space" :can-customize="canCustomize" @permission-denied="_handlePermissionDenied" />
    <div v-else-if="view === 'pages' || view === 'navigation'" class="sv-state">{{ pageText('customizationDenied') }}</div>
    <MediaPanel    v-else-if="view === 'media'"    :key="space.slug" :scope="space" />
    <WritePanel    v-else-if="view === 'write' && canWrite"    :key="space.slug" :space="space" />
    <div v-else-if="view === 'write'" class="sv-state">You do not have permission to write in this space.</div>
    <CustomizePanel :can-edit-media="isAdmin" v-else-if="view === 'customize' && canManage" :key="space.slug" :space="space" :can-customize="canCustomize" @permission-denied="_handlePermissionDenied" />
    <div v-else-if="view === 'customize'" class="sv-state">Only space administrators can customize this space.</div>
    <SettingsPanel  v-else-if="view === 'settings'" :key="space.slug" :space="space" :can-manage="canManage" />
    <SpaceMediaTagsSurface v-else-if="view === 'media-tags' && canManage" :key="`${space.slug}:${route.params.key ?? ''}`" :scope="space" :list-key="route.params.key ? String(route.params.key) : undefined" />
    <div v-else-if="view === 'media-tags'" class="sv-state">{{ t('tagLists.space.accessDenied') }}</div>
    <PortalSurface v-else-if="view === 'portal' && canManage" :key="space.slug" :scope="space" :can-customize="canCustomize" @permission-denied="_handlePermissionDenied" />
    <div v-else-if="view === 'portal'" class="sv-state">{{ t('kanri.shell.spaceView.portalAccessDenied') }}</div>
    <MembersSurface v-else-if="view === 'members' && canManage"  :key="space.slug" :scope="space" />
    <div v-else-if="view === 'members'" class="sv-state">{{ t('kanri.shell.spaceView.membersAccessDenied') }}</div>
    <InvitationsSurface v-else-if="view === 'invitations' && canManage" :key="space.slug" :scope="space" />
    <div v-else-if="view === 'invitations'" class="sv-state">{{ t('kanri.shell.spaceView.invitationsAccessDenied') }}</div>
    <div v-else class="sv-state">{{ t('kanri.shell.spaceView.unknownView') }}</div>
  </template>
</template>

<style scoped>
.sv-state { padding: 40px 28px; color: var(--admin-muted); }
.sv-home { color: var(--admin-accent); }
</style>
