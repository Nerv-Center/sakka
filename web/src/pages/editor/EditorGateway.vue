<script setup lang="ts">
import { computed, markRaw, onBeforeUnmount, ref, shallowRef, watch, type Component } from 'vue'
import { onBeforeRouteLeave, onBeforeRouteUpdate, useRoute, useRouter, type RouteLocationNormalized } from 'vue-router'
import { getMySpacePermission, getSettings, getSpace, listCategories, listSpaces } from '../../api/client'
import { destinationCategories } from '../../api/categories'
import { resolvePostDocument, type PostDocumentState } from '../../api/post-documents'
import { useAuth } from '../../composables/useAuth'
import { useLocale } from '../../composables/useLocale'
import { fileDraftSession, validUuid } from '../../editor/visual/recovery'
import { HttpError, SignedOutError } from '../../api/http-error'
import { keepPageOpenWhenSignedOut } from '../../api/http-request'
import { toErrorMessage } from '../../utils/error'
import { resolveLicense } from '../../editor/resolveLicense'
import type { CategoryInfo, SpaceInfo } from '../../api/types'
import ManagedPostEditor from '../../components/editor/ManagedPostEditor.vue'
import SignedOutPage from '../../components/editor/SignedOutPage.vue'

const route = useRoute(), router = useRouter(), auth = useAuth()
const current = shallowRef<SpaceInfo>(), initial = shallowRef<PostDocumentState>(), categories = ref<CategoryInfo[]>([])
const file = shallowRef<{ location: PostDocumentState['location']; document: PostDocumentState['document']; sourceHash: string; status: PostDocumentState['status'] }>()
const loading = ref(true), error = ref(''), signedOut = ref(false), legacy = ref(false), draftSessionId = ref(''), draftSalt = ref<string | null>(null), category = ref(''), editorKey = ref(0), defaultLicense = ref(''), scheduleUnseen = ref(false)
const lsp = ref({ enabled: false, projectRootUri: '' }), editor = ref<InstanceType<typeof ManagedPostEditor>>()
/** The Typst editor, loaded only for the notes, wiki pages and posts that open in it. */
const typstEditor = shallowRef<Component>()
const liveSpace = computed(() => current.value?.space_type === 'notes' || current.value?.space_type === 'wiki')
async function loadTypstEditor() {
  if (!typstEditor.value) typstEditor.value = markRaw((await import('./EditorDocument.vue')).default)
}
function routeScope(location: Pick<RouteLocationNormalized, 'params' | 'query'>) {
  return JSON.stringify([auth.user.value?.id, location.params.space, location.params.category, location.params.slug,
    location.params.slug ? '' : typeof location.query.draft === 'string' ? location.query.draft : ''])
}
const scopeKey = computed(() => routeScope(route))
let generation = 0, internalScope: string | undefined
async function load() {
  const epoch = ++generation; loading.value = true; error.value = ''; signedOut.value = false; legacy.value = false; current.value = undefined; initial.value = undefined; file.value = undefined; scheduleUnseen.value = false
  // A 401 while loading shows the signed-out page in place of the post page, not the sign-in page.
  const release = keepPageOpenWhenSignedOut()
  try {
    const name = String(route.params.space ?? ''), space = name ? await getSpace(name) : (await listSpaces())[0]
    if (epoch !== generation) return
    if (!space) throw new Error('Create a space before writing an article.')
    current.value = space
    if (space.space_type === 'notes' || space.space_type === 'wiki') { await loadTypstEditor(); return }
    const [items, permission, settings] = await Promise.all([listCategories(space.slug), getMySpacePermission(space.slug), getSettings()])
    if (epoch !== generation) return
    if (!permission.can_write) throw new Error('You do not have permission to edit articles in this space.')
    const open = String(route.params.category ?? '')
    categories.value = destinationCategories(items, open); category.value = open || categories.value[0]?.slug || ''
    // The post page formats its dates with the site's locale.
    useLocale().setSiteConfig(settings.config)
    defaultLicense.value = resolveLicense(null, space, settings.config).name
    lsp.value = { enabled: settings.config.editor?.tinymist_lsp ?? false, projectRootUri: settings.project_root_uri ?? '' }
    const slug = String(route.params.slug ?? '')
    if (slug) {
      let resolved
      try { resolved = await resolvePostDocument(space.slug, category.value, slug) }
      catch (reason) {
        // A post the visual editor cannot read opens in the editor that edits its file directly.
        if (!(reason instanceof HttpError && reason.status === 422 && reason.code === 'unsupported_source')) throw reason
        if (epoch !== generation) return
        await loadTypstEditor()
        if (epoch === generation) legacy.value = true
        return
      }
      if (epoch !== generation) return
      if (resolved.kind === 'record') {
        initial.value = markRaw(resolved.document); category.value = resolved.document.location.category; draftSessionId.value = ''; draftSalt.value = null
      } else {
        file.value = markRaw({ location: resolved.location, document: markRaw(resolved.document), sourceHash: resolved.sourceHash, status: resolved.status })
        category.value = resolved.location.category
        const session = await fileDraftSession(String(auth.user.value?.id ?? ''), resolved.location)
        draftSessionId.value = session.id; draftSalt.value = session.salt
        if (epoch !== generation) return
      }
    } else {
      const query = typeof route.query.draft === 'string' ? route.query.draft : ''
      draftSessionId.value = validUuid(query) ? query : crypto.randomUUID(); draftSalt.value = null
      if (query !== draftSessionId.value) {
        const query = { ...route.query, draft: draftSessionId.value }
        internalScope = routeScope({ params: route.params, query })
        const failure = await router.replace({ path: route.path, query })
        if (failure) internalScope = undefined
        if (epoch !== generation) return
      }
    }
    editorKey.value++
  } catch (reason) {
    if (epoch !== generation) return
    if (reason instanceof SignedOutError) signedOut.value = true
    else error.value = toErrorMessage(reason)
  }
  finally { release(); if (epoch === generation) loading.value = false }
}
/** Back from signing in, possibly in another tab: the same user loads the post again, anyone else leaves the page signed out. */
async function signedInAgain() {
  if (!signedOut.value) return
  const id = await auth.currentUserId()
  if (signedOut.value && mounted && id !== null && id === String(auth.user.value?.id ?? '')) await load()
}
window.addEventListener('focus', signedInAgain)
function back() { void router.push(current.value ? `/s/${encodeURIComponent(current.value.slug)}/posts` : '/home') }
/** Leave checks not yet settled, the newest save confirmed meanwhile, and whether the page is still open. */
let leaveChecks = 0, savedWhileLeaving: PostDocumentState | undefined, mounted = true
function saved(state: PostDocumentState) {
  // Replacing the URL now would cancel the navigation the leave check is guarding.
  if (leaveChecks) { savedWhileLeaving = state; return }
  const path = `/write/${encodeURIComponent(state.location.space)}/${encodeURIComponent(state.location.category)}/${encodeURIComponent(state.location.slug)}`
  if (route.path === path) return
  // The live owner has already accepted this identity. Updating its URL must not remount it.
  if (editor.value?.owner?.saved.value?.postId === state.postId && current.value?.slug === state.location.space) {
    internalScope = routeScope({ params: { space: state.location.space, category: state.location.category, slug: state.location.slug }, query: {} })
  }
  void router.replace({ path }).then(failure => { if (failure) internalScope = undefined }).catch(() => { internalScope = undefined })
}
/**
 * Opens the given saved draft in a new editor. Without one, a post never saved as a record opens again from the start.
 * `unseen`: the author has not seen the schedule of that draft, so the new editor says when it lacks the draft's text.
 */
async function restored(state: PostDocumentState | undefined, unseen = false) {
  if (state) { initial.value = markRaw(state); scheduleUnseen.value = unseen; editorKey.value++; return }
  if (!route.params.slug) {
    // A new draft id, so the next editor reads no copy. The move is internal: no leave check, no second load.
    const query = { ...route.query, draft: crypto.randomUUID() }
    internalScope = routeScope({ params: route.params, query })
    const failure = await router.replace({ path: route.path, query })
    if (failure) { internalScope = undefined; return }
  }
  await load()
}
/**
 * Resolves once the navigation being guarded has ended and the browser shows the router's URL again.
 * A cancelled Back or Forward is undone by a browser traversal that runs after the router gives up on it.
 */
function navigationSettled(): Promise<void> {
  return new Promise(resolve => {
    let stopAfterEach = router.afterEach(check)
    function check() {
      stopAfterEach(); window.removeEventListener('popstate', check)
      if (router.options.history.location === router.currentRoute.value.fullPath) { resolve(); return }
      window.addEventListener('popstate', check); stopAfterEach = router.afterEach(check)
    }
  })
}
type EditorCheck = (open: InstanceType<typeof ManagedPostEditor>) => Promise<boolean>
const leaveCheck: EditorCheck = open => open.canLeave()
/**
 * Runs one of the editor's checks of whether the page may go (leaving by default). A save confirmed during the
 * check is held: when the editor answers false, the URL moves to the saved post once a guarded navigation has
 * settled, or at once without one. When it answers true or throws, the held change is dropped and the URL stays
 * as it was, even if the page then stays.
 */
async function canLeave(navigation: boolean, check: EditorCheck = leaveCheck) {
  leaveChecks++
  let answered = false, stay = false
  // Listening starts before the check, so the guarded navigation's end is not missed.
  const settled = navigation ? navigationSettled() : Promise.resolve()
  try { const leave = editor.value ? await check(editor.value) : true; answered = true; stay = !leave; return leave }
  finally {
    // A check that threw fails the navigation without `afterEach`, so nothing is waited for or applied.
    void (answered ? settled : Promise.resolve()).then(() => {
      if (--leaveChecks) return
      const kept = savedWhileLeaving
      savedWhileLeaving = undefined
      if (kept && stay && mounted) saved(kept)
    })
  }
}
onBeforeRouteLeave(() => canLeave(true))
onBeforeRouteUpdate(async to => {
  if (routeScope(to) === internalScope) return true
  if (routeScope(to) === scopeKey.value) return true
  return canLeave(true)
})
const stopLogout = auth.onBeforeLogout(() => canLeave(false, open => open.canSignOut()))
// Only once every check has allowed the logout: a refused logout leaves the editor saving.
const stopLogoutHook = auth.onLogout(() => { editor.value?.stopForSignOut() })
/**
 * Whether a route change keeps the same signed-in user in the notes or wiki space already open. The Typst editor
 * then remounts through its key, and the space is not loaded again.
 */
function staysInLiveSpace(key: string, previous: string | undefined) {
  if (!previous || loading.value || error.value || !liveSpace.value || !typstEditor.value) return false
  const [user, space] = JSON.parse(key) as unknown[], [previousUser, previousSpace] = JSON.parse(previous) as unknown[]
  return user === previousUser && space === previousSpace && space === current.value?.slug
}
watch(scopeKey, (key, previous) => {
  if (key === internalScope) { internalScope = undefined; return }
  if (staysInLiveSpace(key, previous)) return
  void load()
}, { immediate: true })
onBeforeUnmount(() => { mounted = false; generation++; stopLogout(); stopLogoutHook(); window.removeEventListener('focus', signedInAgain) })
</script>
<template>
  <SignedOutPage v-if="signedOut" :space-name="current?.name ?? ''" />
  <section v-else-if="loading || error" class="gateway-state"><p :role="error ? 'alert' : 'status'">{{ error || 'Loading article…' }}</p><button v-if="error" @click="load">Retry</button><button v-if="error" @click="back">Back to posts</button></section>
  <component :is="typstEditor" v-else-if="(legacy || liveSpace) && typstEditor && auth.user.value" :key="scopeKey" @missing="error = $event" />
  <ManagedPostEditor v-else-if="current && auth.user.value" :key="editorKey" ref="editor" :user-id="String(auth.user.value.id)" :author="auth.user.value.display_name || auth.user.value.username" :username="auth.user.value.username" :space="current.slug" :space-name="current.name" :visibility="current.default_visibility ?? 'public'" :category="category" :categories="categories" :default-license="defaultLicense" :draft-session-id="draftSessionId" :draft-salt="draftSalt" :initial="initial" :file="file" :lsp="lsp" :schedule-unseen="scheduleUnseen" @back="back" @saved="saved" @restored="restored" />
</template>
<style scoped>
.gateway-state { min-height: 100dvh; padding: 48px; background: var(--admin-bg); color: var(--admin-fg); }
.gateway-state button { min-height: 44px; margin-right: 8px; padding: 8px 15px; border: 1px solid var(--admin-border); border-radius: 4px; background: var(--admin-surface); color: var(--admin-fg); cursor: pointer; }
</style>
