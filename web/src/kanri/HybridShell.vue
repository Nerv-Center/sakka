<script setup lang="ts">
/**
 * Kanri — the scope-primary navigation shell (Discord/VSCode shape).
 *
 * Route-driven layout. The shell renders <RouterView/> as its surface; domain
 * tabs + grouped sub-nav come from useShellNav. The context header and rail
 * active state are derived from shell.level/shell.space, not query params.
 */
import { ref, computed, defineAsyncComponent, nextTick, watch, onMounted, onUnmounted } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useRoleLabel } from '@/composables/useRoleLabel'
import { listSpaces } from '@/api/client'
import type { SpaceInfo } from '@/api/types'
import { useOperator } from '@/composables/useOperator'
import { useAuth } from '@/composables/useAuth'
import { useAdminTheme } from '@/composables/useAdminTheme'
import { useShellNav } from './useShellNav'
import { spaceViewPath } from './shell-nav-map'
import { railSpaces } from './rail-spaces'
import { buildShellSearch } from './shell-search'
import SearchPalette from './SearchPalette.vue'
import WorkspaceNavigation from './WorkspaceNavigation.vue'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { useNavigationI18n } from '@/composables/useNavigationI18n'
import type { ShellSearchItem } from './shell-search'
import { isModalDialogOpen } from '@/utils/modal-dialog'
import OtherUserStatus from '@/components/OtherUserStatus.vue'
import { useOtherUser, usePageReadOnly } from '@/composables/useOtherUser'

// The phone menu is closed until its button is pressed, so it loads then.
const ShellMenuDrawer = defineAsyncComponent(() => import('./ShellMenuDrawer.vue'))
const { t, locale } = useI18n()
const roleLabel = useRoleLabel()
const { t: navText } = useNavigationI18n()

const { user, logout } = useAuth()
const { isOperator } = useOperator()
const { windowClosed: otherUserWindowClosed } = useOtherUser()
const readOnly = usePageReadOnly()
const router = useRouter()

const launcherOpen = ref(false)
const spacePickerOpen = ref(false)

const spaces = ref<SpaceInfo[]>([])
const spacesLoading = ref(true)
const spacesError = ref(false)
async function loadSpaces() {
  spacesLoading.value = true; spacesError.value = false
  try { spaces.value = await listSpaces() } catch { spacesError.value = true }
  finally { spacesLoading.value = false }
}
onMounted(loadSpaces)

const { shell, spacePerm, goView, goDomain } = useShellNav(user)
const compactRail = useBreakpoint('(max-height: 600px)')
const shortRail = useBreakpoint('(max-height: 500px)')
// On a phone the rail, area tabs and view strip fold into one menu.
const phone = useBreakpoint('(max-width: 600px)')
const railSize = computed(() => shortRail.value ? 0 : compactRail.value ? 2 : 4)
const railSpaceList = computed(() => {
  const bySlug = new Map(spaces.value.map(space => [space.slug, space]))
  return railSpaces(spaces.value, shell.value.space ?? null, railSize.value, locale.value)
    .flatMap(slug => bySlug.has(slug) ? [bySlug.get(slug)!] : [])
})
const spaceItems = computed<ShellSearchItem[]>(() => spaces.value.map(space => ({
  id: space.slug, label: space.name, location: space.slug, kind: 'space',
  path: spaceViewPath(space.slug, 'overview'), scope: space.slug,
})))
function openSpacePicker() { launcherOpen.value = false; acctMenuOpen.value = false; spacePickerOpen.value = true }
function _handleSpaceNavigate(path: string) { spacePickerOpen.value = false; void router.push(path) }

const isVisualEditor = computed(() => ['layout', 'portal'].includes(shell.value.view) || (shell.value.level === 'space' && ['pages', 'navigation'].includes(shell.value.view)))

const isAdmin = computed(() => user.value?.role === 'admin')
const activeSpace = computed(() => spaces.value.find(s => s.slug === shell.value.space) || null)
const roleChip = computed(() => {
  if (shell.value.level !== 'space') return null
  if (spacePerm.value?.role) return roleLabel(spacePerm.value.role)
  // A system admin with no explicit per-space role: label it by what it is —
  // an instance-wide admin, not "site admin" (the convention is instance/system
  // = "instance admin", per-space = "space admin").
  return isAdmin.value ? roleLabel('instance-admin') : null
})

function goHouse() { router.push(isAdmin.value ? '/admin/dashboard' : '/home') }
function goSpace(slug: string) { router.push(spaceViewPath(slug, 'overview')) }
function goSettings() { router.push('/admin/settings') }
function _handleNewSpace() {
  spacePickerOpen.value = false
  if (isAdmin.value) void router.push({ path: '/admin/spaces', query: { create: 'space' } })
}
function _onSpaceCreated(space: SpaceInfo) {
  const index = spaces.value.findIndex(s => s.slug === space.slug)
  if (index === -1) spaces.value.push(space)
  else spaces.value[index] = space
}

// Account menu (profile + sign out), anchored to the rail account button.
const acctMenuOpen = ref(false)
function goProfile() { acctMenuOpen.value = false; router.push('/profile') }
async function signOut() { acctMenuOpen.value = false; await logout() }

function spaceInitial(s: SpaceInfo) { return (s.name || s.slug).trim().charAt(0).toUpperCase() }
const accountInitial = computed(() =>
  (user.value?.display_name || user.value?.username || '?').trim().charAt(0).toUpperCase())

// Theme mode cycle (Auto → Light → Dark) — shares the global useAdminTheme
// state, so it persists + syncs like every other theme preference.
const { mode: themeMode, resolvedMode, setMode } = useAdminTheme()
const themeIcon = computed(() =>
  themeMode.value === 'auto' ? 'i-carbon-contrast'
  : themeMode.value === 'light' ? 'i-carbon-sun'
  : 'i-carbon-asleep')
const themeTitle = computed(() =>
  themeMode.value === 'auto'
    ? t('kanri.shell.hybridShell.themeAutoTitle', { mode: resolvedMode.value })
    : t('kanri.shell.hybridShell.themeTitle', { mode: themeMode.value }))
function cycleMode() {
  const order = ['auto', 'light', 'dark'] as const
  setMode(order[(order.indexOf(themeMode.value) + 1) % order.length]!)
}

// Phone menu: the drawer is mounted only while open.
const menuOpen = ref(false)
const menuButton = ref<HTMLButtonElement | null>(null)
const menuScope = computed(() => shell.value.level === 'space' && activeSpace.value
  ? { glyph: spaceInitial(activeSpace.value), name: activeSpace.value.name, kind: activeSpace.value.space_type }
  : shell.value.level === 'account'
    ? { glyph: accountInitial.value, name: t('kanri.shell.hybridShell.ctxAccountTitle'), kind: '' }
    : { glyph: 'さ', name: t('kanri.shell.hybridShell.ctxInstanceTitle'), kind: '' })
/** Close the menu; focus goes back to its button unless another dialog takes over. */
function closeMenu(refocus = true) {
  menuOpen.value = false
  if (refocus) void nextTick(() => menuButton.value?.focus())
}
// Past phone width the menu button is gone, so close the drawer with nothing to refocus.
watch(phone, isPhone => { if (!isPhone) closeMenu(false) })
function _handleMenuNavigate(path: string) { closeMenu(); goView(path) }
function _handleMenuPickSpace() { closeMenu(false); openSpacePicker() }
function _handleMenuSettings() { closeMenu(); goSettings() }
function _handleMenuProfile() { closeMenu(); goProfile() }
function _handleMenuSignOut() { closeMenu(false); void signOut() }

// One search surface for fields, pages, and reader-visible spaces.
const searchItems = computed(() => buildShellSearch({ nav: shell.value, isAdmin: isAdmin.value, isOperator: isOperator.value, spaces: spaces.value }, t))
function openLauncher() { spacePickerOpen.value = false; acctMenuOpen.value = false; launcherOpen.value = true }
function closeLauncher() { launcherOpen.value = false }
function _handleSearchNavigate(path: string) { closeLauncher(); router.push(path) }

function onKey(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || event.repeat || spacePickerOpen.value) return
  const launcherKey = (event.metaKey || event.ctrlKey) && !event.altKey && event.key.toLowerCase() === 'k'
  // Ctrl+K closes the launcher, a modal dialog itself; any other open modal
  // dialog keeps both shortcuts from opening the launcher behind it.
  if (launcherKey && launcherOpen.value) {
    event.preventDefault()
    closeLauncher()
  } else if (isModalDialogOpen()) {
    return
  } else if (launcherKey) {
    event.preventDefault()
    openLauncher()
  } else if (event.key === '/' && !event.ctrlKey && !event.metaKey && !event.altKey && !launcherOpen.value) {
    const target = event.target
    if (target instanceof Element && target.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="textbox"]')) return
    event.preventDefault()
    openLauncher()
  }
}
onMounted(() => window.addEventListener('keydown', onKey))
onUnmounted(() => window.removeEventListener('keydown', onKey))
</script>

<template>
  <div class="kanri-shell">
    <!-- permanent scope rail -->
    <nav v-if="!phone" class="kanri-rail" :aria-label="t('kanri.shell.hybridShell.railAriaLabel')">
      <button
        class="kanri-rail-mark" :class="{ on: shell.level === 'global' && shell.domain !== 'admin' }"
        :title="t('kanri.shell.hybridShell.railHouseTitle')" data-testid="kanri-rail-house"
        @click="goHouse"
      >さ</button>

      <button class="kanri-rail-space kanri-rail-picker" data-testid="kanri-rail-spaces" :aria-label="navText('spaces')" :aria-expanded="spacePickerOpen" aria-haspopup="dialog" @click="openSpacePicker">
        <span class="i-carbon-apps" aria-hidden="true" /><small>{{ navText('spaces') }}</small>
      </button>

      <button
        v-for="s in railSpaceList" :key="s.slug"
        class="kanri-rail-space" :class="{ on: shell.level === 'space' && s.slug === shell.space }"
        :title="s.name" :aria-label="s.name" :aria-current="shell.level === 'space' && s.slug === shell.space ? 'page' : undefined" :data-testid="`kanri-rail-space-${s.slug}`"
        @click="goSpace(s.slug)"
      >
        <span v-if="shell.level === 'space' && s.slug === shell.space" class="kanri-rail-ind"></span>
        {{ spaceInitial(s) }}
      </button>

      <button v-if="isAdmin && !shortRail" class="kanri-rail-add" :title="t('kanri.shell.hybridShell.railNewSpaceTitle')"
        :aria-label="t('kanri.shell.hybridShell.railNewSpaceTitle')" data-testid="kanri-rail-new" @click="_handleNewSpace">
        <span class="i-carbon-add" aria-hidden="true"></span>
      </button>

      <div class="kanri-rail-foot">
        <button
          class="kanri-rail-gear" :title="themeTitle"
          data-testid="kanri-rail-theme" @click="cycleMode"
        ><span :class="themeIcon"></span></button>
        <button
          v-if="isAdmin" class="kanri-rail-gear" :class="{ on: shell.level === 'global' && shell.domain === 'admin' }"
          :title="t('kanri.shell.hybridShell.railSettingsTitle')" data-testid="kanri-rail-settings"
          @click="goSettings"
        ><span class="i-carbon-settings"></span></button>
        <div class="kanri-rail-acct-wrap">
          <button
            class="kanri-rail-acct" :class="{ on: shell.level === 'account' || acctMenuOpen }"
            :title="user?.username || t('kanri.shell.hybridShell.accountFallback')"
            data-testid="kanri-rail-account" @click="acctMenuOpen = !acctMenuOpen"
          >{{ accountInitial }}</button>
          <div v-if="acctMenuOpen" class="kanri-acct-menu" data-testid="kanri-account-menu">
            <div class="kanri-acct-name">{{ user?.username || t('kanri.shell.hybridShell.accountFallback') }}</div>
            <button class="kanri-acct-item" data-testid="kanri-account-profile" @click="goProfile">
              <span class="i-carbon-user-avatar"></span> {{ t('kanri.shell.hybridShell.accountProfile') }}
            </button>
            <button class="kanri-acct-item" data-testid="kanri-account-signout" @click="signOut">
              <span class="i-carbon-logout"></span> {{ t('kanri.shell.hybridShell.accountSignOut') }}
            </button>
          </div>
        </div>
      </div>
    </nav>

    <!-- main column -->
    <div class="kanri-main">
      <!-- context header band -->
      <header class="kanri-head">
        <div class="kanri-head-top" :class="{ 'kanri-head-top--phone': phone }">
          <button
            v-if="phone" ref="menuButton" type="button" class="kanri-menu-button" data-testid="kanri-menu-button"
            :aria-label="navText('menu')" aria-haspopup="dialog" :aria-expanded="menuOpen" @click="menuOpen = true"
          ><span class="i-carbon-menu" aria-hidden="true"></span></button>
          <!-- On a phone the message about the other user takes this place. -->
          <div v-if="!phone || !otherUserWindowClosed" class="kanri-ctx">
            <template v-if="shell.level === 'space' && activeSpace">
              <span class="kanri-ctx-glyph">{{ spaceInitial(activeSpace) }}</span>
              <div class="kanri-ctx-text">
                <div class="kanri-ctx-title-row">
                  <h1 class="kanri-ctx-title" :class="{ 'kanri-ctx-title--phone': phone }" :title="phone ? activeSpace.name : undefined">{{ activeSpace.name }}</h1>
                  <span v-if="!phone" class="kanri-kind">{{ activeSpace.space_type }}</span>
                  <span v-if="roleChip && !phone" class="kanri-role" data-testid="kanri-role-chip">{{ roleChip }}</span>
                </div>
                <div v-if="!phone" class="kanri-ctx-sub">{{ activeSpace.description || '\u00A0' }}</div>
              </div>
            </template>
            <template v-else-if="shell.level === 'account'">
              <span class="kanri-ctx-glyph">{{ accountInitial }}</span>
              <div class="kanri-ctx-text">
                <h1 class="kanri-ctx-title" :class="{ 'kanri-ctx-title--phone': phone }">{{ t('kanri.shell.hybridShell.ctxAccountTitle') }}</h1>
              </div>
            </template>
            <template v-else>
              <span class="kanri-ctx-glyph kanri-ctx-mark">さ</span>
              <div class="kanri-ctx-text">
                <h1 class="kanri-ctx-title" :class="{ 'kanri-ctx-title--phone': phone }">{{ t('kanri.shell.hybridShell.ctxInstanceTitle') }}</h1>
              </div>
            </template>
          </div>

          <OtherUserStatus v-if="otherUserWindowClosed" class="kanri-other-user" />
          <button
            class="kanri-jump"
            data-testid="kanri-jump"
            :aria-label="t('kanri.shell.hybridShell.jumpLabel')"
            :title="t('kanri.shell.hybridShell.jumpLabel')"
            @click="openLauncher"
          >
            <span class="i-carbon-search"></span>
            <span v-if="!phone" class="kanri-jump-label">{{ t('kanri.shell.hybridShell.jumpLabel') }}</span>
            <kbd v-if="!phone" class="kanri-kbd">Ctrl K</kbd>
          </button>
        </div>

        <!-- domain tabs -->
        <nav v-if="!phone" class="kanri-tabs" :aria-label="t('kanri.shell.hybridShell.tabsAriaLabel')">
          <button
            v-for="tab in shell.tabs" :key="tab.id"
            class="kanri-tab" :class="{ on: shell.domain === tab.id }"
            :data-testid="`kanri-tab-${tab.id}`"
            :aria-current="shell.domain === tab.id ? 'page' : undefined"
            @click="goDomain(tab)"
          ><span :class="tab.icon"></span>{{ t(tab.labelKey) }}</button>
        </nav>
      </header>

      <!-- body: grouped sub-nav + the routed page -->
      <WorkspaceNavigation class="kanri-body"
        :groups="shell.subnav" :active-id="shell.view"
        :label="t('kanri.shell.hybridShell.subnavAriaLabel')"
        :hide-nav="phone"
        @navigate="goView">
        <main class="kanri-surface" :class="{ 'own-scroll': $route.meta.ownScroll || isVisualEditor }">
          <!-- Disables every control of the page while another user is signed in; draws no box of its own. -->
          <fieldset class="contents" role="presentation" :disabled="readOnly">
            <RouterView v-slot="{ Component, route }">
              <component
                :is="Component"
                :key="route.name === 'space-editor' ? route.path : undefined"
                v-on="route.meta.atom === 'spaces' ? { 'space-created': _onSpaceCreated } : {}"
              />
            </RouterView>
          </fieldset>
        </main>
      </WorkspaceNavigation>
    </div>

    <!-- account-menu click-away scrim -->
    <div v-if="acctMenuOpen" class="kanri-acct-scrim" @click="acctMenuOpen = false"></div>

    <ShellMenuDrawer
      v-if="menuOpen" :scope-glyph="menuScope.glyph" :scope-name="menuScope.name" :scope-kind="menuScope.kind"
      :domains="shell.tabs" :active-view="shell.view" :theme-icon="themeIcon" :theme-title="themeTitle"
      :show-settings="isAdmin" :menu-label="navText('menu')"
      @close="closeMenu()" @navigate="_handleMenuNavigate" @pick-space="_handleMenuPickSpace" @cycle-theme="cycleMode"
      @settings="_handleMenuSettings" @profile="_handleMenuProfile" @sign-out="_handleMenuSignOut"
    />

    <SearchPalette v-if="launcherOpen" :items="searchItems" :context="shell" @close="closeLauncher" @navigate="_handleSearchNavigate" />
    <SearchPalette v-if="spacePickerOpen" :title="navText('spaces')" :items="spaceItems" :context="shell" :loading="spacesLoading" :error="spacesError ? navText('spaceError') : ''" @retry="loadSpaces" @close="spacePickerOpen = false" @navigate="_handleSpaceNavigate">
      <template v-if="isAdmin" #actions>
        <button class="btn-secondary" @click="_handleSpaceNavigate('/admin/spaces')">{{ navText('manageSpaces') }}</button>
        <button class="btn-secondary" data-testid="picker-new-space" @click="_handleNewSpace"><span class="i-carbon-add" aria-hidden="true" /> {{ navText('newSpace') }}</button>
      </template>
    </SearchPalette>
  </div>
</template>

<style scoped>
.kanri-shell {
  height: 100dvh;
  display: flex;
  background: var(--admin-bg);
  color: var(--admin-fg);
  font-family: ui-sans-serif, system-ui, sans-serif;
}

/* ---- scope rail ---- */
.kanri-rail {
  width: 66px; flex-shrink: 0;
  background: #0d2240;
  --admin-focus-ring: #fff; /* keyboard focus on the always-dark rail */
  display: flex; flex-direction: column; align-items: center;
  padding: 12px 0; gap: 6px;
}
.kanri-rail-mark {
  width: 42px; height: 42px; border-radius: 11px; border: none; cursor: pointer;
  margin-bottom: 4px; font-size: 18px; font-weight: 500;
  background: rgba(255,255,255,.08); color: #fff;
  display: flex; align-items: center; justify-content: center;
}
.kanri-rail-mark.on { background: #fff; color: #0d2240; } /* theme-token-allow: active marker on always-dark rail */
.kanri-rail-div { width: 24px; height: 1px; background: rgba(255,255,255,.14); margin: 2px 0 4px; }
.kanri-rail-space {
  position: relative;
  width: 42px; height: 42px; border-radius: 11px; border: none; cursor: pointer;
  font-size: 16px; font-weight: 600;
  background: rgba(255,255,255,.06); color: #e7eef8;
  display: flex; align-items: center; justify-content: center;
  transition: background .14s, border-radius .14s;
}
.kanri-rail-space:hover { background: rgba(255,255,255,.16); border-radius: 13px; }
.kanri-rail > button, .kanri-rail-foot { flex-shrink: 0; }
.kanri-rail-picker { height: 52px; flex-direction: column; gap: 2px; }
.kanri-rail-picker small { font-size: 10px; font-weight: 400; }
.kanri-rail-space.on { background: #fff; color: var(--admin-accent); } /* theme-token-allow: active marker on always-dark rail */
.kanri-rail-ind {
  position: absolute; left: -12px; top: 50%; transform: translateY(-50%);
  width: 3px; height: 22px; border-radius: 2px; background: #fff; /* theme-token-allow: active marker on always-dark rail */
}
.kanri-rail-add {
  width: 42px; height: 42px; border-radius: 11px; margin-top: 2px; cursor: pointer;
  border: 1px dashed rgba(255,255,255,.25); background: transparent;
  color: rgba(255,255,255,.6); font-size: 16px;
  display: flex; align-items: center; justify-content: center;
}
.kanri-rail-foot { margin-top: auto; display: flex; flex-direction: column; align-items: center; gap: 8px; }
.kanri-rail-gear {
  width: 38px; height: 38px; border-radius: 10px; border: none; cursor: pointer;
  background: transparent; color: rgba(255,255,255,.7); font-size: 15px;
  display: flex; align-items: center; justify-content: center;
}
.kanri-rail-gear.on { background: #fff; color: #0d2240; } /* theme-token-allow: active marker on always-dark rail */
.kanri-rail-acct {
  width: 32px; height: 32px; border-radius: 50%;
  background: var(--admin-accent); color: #fff;
  display: flex; align-items: center; justify-content: center;
  font-size: 13px; font-weight: 600; cursor: pointer; border: none;
}
.kanri-rail-acct.on { box-shadow: 0 0 0 2px #0d2240, 0 0 0 4px #fff; }

/* ---- main column ---- */
.kanri-main { flex: 1; min-width: 0; display: flex; flex-direction: column; }
.kanri-head {
  background: var(--admin-surface);
  border-bottom: 1px solid var(--admin-border);
  padding: 0 24px;
}
.kanri-head-top { display: flex; align-items: flex-start; justify-content: space-between; padding-top: 14px; gap: 16px; }
.kanri-ctx { display: flex; align-items: center; gap: 13px; padding-bottom: 13px; min-width: 0; }
.kanri-ctx-glyph {
  width: 36px; height: 36px; border-radius: 8px; flex-shrink: 0;
  background: var(--admin-accent-soft); border: 1px solid var(--admin-border);
  color: var(--admin-accent-text); font-weight: 600;
  display: flex; align-items: center; justify-content: center; font-size: 17px;
}
.kanri-ctx-mark { background: var(--admin-accent); color: #fff; border: none; }
.kanri-ctx-text { min-width: 0; }
.kanri-ctx-title { font-size: 19px; font-weight: 600; letter-spacing: -0.01em; margin: 0; }
.kanri-ctx-title-row { display: flex; align-items: center; gap: 9px; }
.kanri-kind { font-size: 9px; letter-spacing: .12em; text-transform: uppercase; color: var(--admin-muted); border: 1px solid var(--admin-border); border-radius: 3px; padding: 2px 7px; }
.kanri-role { font-size: 8.5px; letter-spacing: .12em; text-transform: uppercase; color: var(--admin-accent); border: 1px solid var(--admin-border); border-radius: 999px; padding: 2px 8px; }
.kanri-ctx-sub { font-size: 13px; color: var(--admin-muted); margin-top: 2px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.kanri-jump {
  display: flex; align-items: center; gap: 10px; flex-shrink: 0; margin-top: 6px;
  background: var(--admin-accent-soft); border: 1px solid var(--admin-border);
  border-radius: 999px; padding: 6px 12px 6px 14px; cursor: pointer; color: var(--admin-muted);
}
.kanri-jump:hover { border-color: var(--admin-accent); }
.kanri-other-user { margin: 4px 0 0 auto; }
.kanri-jump-label { font-size: 13px; }
.kanri-kbd {
  font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 9px; letter-spacing: .08em;
  border: 1px solid var(--admin-border); border-radius: 4px; padding: 1px 5px; opacity: .7;
}
.kanri-tabs { display: flex; gap: 4px; }
.kanri-tab {
  display: flex; align-items: center; gap: 8px; background: transparent; border: none; cursor: pointer;
  padding: 9px 13px 12px; margin-bottom: -1px;
  font-size: 10.5px; letter-spacing: .13em; text-transform: uppercase;
  color: var(--admin-muted); border-bottom: 2px solid transparent;
}
.kanri-tab:hover { color: var(--admin-fg); }
.kanri-tab.on { color: var(--admin-accent); border-bottom-color: var(--admin-accent); }
/* On narrow screens the tab strip scrolls, which clips what overflows it, so
   the focus ring is drawn inside the tab, at every width for one look. */
.kanri-tab:focus-visible { outline-offset: -2px; }

/* ---- phone menu button ---- */
.kanri-menu-button {
  width: 44px; height: 44px; flex-shrink: 0; border: 0; border-radius: 10px; cursor: pointer;
  display: flex; align-items: center; justify-content: center;
  background: transparent; color: var(--admin-fg); font-size: 20px;
}
.kanri-menu-button:hover { background: var(--admin-accent-soft); }

/* ---- routed surface ---- */
.kanri-surface { flex: 1; min-height: 0; min-width: 0; overflow: auto; }
/* own-scroll pages (editors, the media grid) root themselves on a
   `flex-1 … overflow-*` element, so the surface must be a flex column with a
   bounded height — otherwise flex-1 collapses, the page's inner scroll never
   activates, and this overflow:hidden surface just clips the overflow. */
.kanri-surface.own-scroll { overflow: hidden; display: flex; flex-direction: column; }

/* ---- account menu ---- */
.kanri-rail-acct-wrap { position: relative; }
.kanri-acct-scrim { position: fixed; inset: 0; z-index: 55; }
.kanri-acct-menu {
  position: absolute; bottom: 0; left: calc(100% + 10px); z-index: 56;
  min-width: 170px; padding: 5px;
  background: var(--admin-surface); border: 1px solid var(--admin-border);
  border-radius: 10px; box-shadow: 0 18px 50px rgba(13,34,64,.28);
}
.kanri-acct-name {
  font-size: 11px; color: var(--admin-muted); padding: 6px 9px 8px;
  border-bottom: 1px solid var(--admin-border); margin-bottom: 4px;
  overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 200px;
}
.kanri-acct-item {
  display: flex; align-items: center; gap: 9px; width: 100%;
  padding: 8px 9px; border: 0; border-radius: 7px; background: transparent;
  color: var(--admin-fg); font: inherit; font-size: 13px; cursor: pointer; text-align: left;
}
.kanri-acct-item:hover { background: var(--admin-accent-soft); }

/* Compact header; workspace navigation owns its own width budget. */
@media (max-width: 760px) {
  .kanri-head { padding-inline: 12px; }
  .kanri-head-top { gap: 8px; flex-wrap: wrap; }
  .kanri-ctx { gap: 9px; }
  .kanri-ctx-title { font-size: 17px; }
  .kanri-ctx-sub { font-size: 12px; }

  .kanri-jump {
    width: 34px;
    height: 34px;
    justify-content: center;
    padding: 0;
    gap: 0;
  }
  .kanri-jump-label,
  .kanri-jump .kanri-kbd { display: none; }

  .kanri-tabs {
    overflow-x: auto;
    overflow-y: hidden;
    scrollbar-color: var(--admin-border) var(--admin-surface);
    overscroll-behavior-inline: contain;
    scrollbar-width: thin;
  }
  .kanri-tab { flex: 0 0 auto; }
}
@media(max-width:600px) {
  .kanri-head { padding-inline: 6px; }
  .kanri-head-top--phone { align-items: center; flex-wrap: nowrap; gap: 8px; padding-block: 8px; }
  .kanri-head-top--phone .kanri-ctx { flex: 1; padding-bottom: 0; }
  .kanri-head-top--phone .kanri-ctx-text, .kanri-head-top--phone .kanri-ctx-title-row { min-width: 0; }
  .kanri-ctx-title--phone { font-size: 17px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .kanri-head-top--phone .kanri-jump { margin-top: 0; }
  .kanri-jump { width: 44px; height: 44px; }
}
</style>
