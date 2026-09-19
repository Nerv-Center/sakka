<script setup lang="ts">
/**
 * Kanri — the scope-primary navigation shell (Discord/VSCode shape).
 *
 * Route-driven layout. The shell renders <RouterView/> as its surface; domain
 * tabs + grouped sub-nav come from useShellNav. The context header and rail
 * active state are derived from shell.level/shell.space, not query params.
 */
import { ref, computed, onMounted, onUnmounted } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { listSpaces } from '@/api/client'
import type { SpaceInfo } from '@/api/types'
import { useAuth } from '@/composables/useAuth'
import { useAdminTheme } from '@/composables/useAdminTheme'
import { useShellNav } from './useShellNav'
import { HOUSE_DOMAINS, spaceViewPath } from './shell-nav-map'

const { t } = useI18n()

const { user, logout } = useAuth()
const router = useRouter()

const launcherOpen = ref(false)

const spaces = ref<SpaceInfo[]>([])
onMounted(async () => {
  try { spaces.value = await listSpaces() } catch { /* keep empty on failure */ }
})

const { shell, spacePerm, goView, goDomain } = useShellNav(user)

const isAdmin = computed(() => user.value?.role === 'admin')
const activeSpace = computed(() => spaces.value.find(s => s.slug === shell.value.space) || null)
const roleChip = computed(() => {
  if (shell.value.level !== 'space') return null
  if (spacePerm.value?.role) return spacePerm.value.role
  // A system admin with no explicit per-space role: label it by what it is —
  // an instance-wide admin, not "site admin" (the convention is instance/system
  // = "instance admin", per-space = "space admin").
  return isAdmin.value ? 'instance admin' : null
})

function goHouse() { router.push(isAdmin.value ? '/admin/dashboard' : '/home') }
function goSpace(slug: string) { router.push(spaceViewPath(slug, 'overview')) }
function goSettings() { router.push('/admin/settings') }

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

// ⌘K launcher ---------------------------------------------------------------
const query = ref('')
interface JumpItem { kind: 'house' | 'space'; id: string; label: string; hint: string; go: () => void }
const jumpItems = computed<JumpItem[]>(() => {
  const items: JumpItem[] = []
  for (const d of shell.value.tabs)
    for (const g of d.groups)
      for (const v of g.views)
        items.push({ kind: 'house', id: 'g-' + v.id, label: v.label, hint: t('kanri.shell.hybridShell.launcherHintInstance'), go: () => { closeLauncher(); router.push(v.path) } })
  // Account pages (profile, MFA) carry no domain tabs; still let the launcher
  // reach the house. Admins get the full house views; non-admins — whose house
  // views are all admin-only — get a single Home entry to their /home landing.
  if (!shell.value.tabs.length) {
    if (isAdmin.value) {
      for (const d of HOUSE_DOMAINS)
        for (const g of d.groups)
          for (const v of g.views)
            items.push({ kind: 'house', id: 'g-' + v.id, label: v.label, hint: t('kanri.shell.hybridShell.launcherHintInstance'), go: () => { closeLauncher(); router.push(v.path) } })
    } else {
      items.push({ kind: 'house', id: 'home', label: t('kanri.shell.hybridShell.launcherHome'), hint: t('kanri.shell.hybridShell.launcherHintInstance'), go: () => { closeLauncher(); router.push('/home') } })
    }
  }
  for (const s of spaces.value)
    items.push({ kind: 'space', id: s.slug, label: s.name, hint: '/' + s.slug, go: () => { goSpace(s.slug); closeLauncher() } })
  return items
})
const filteredJump = computed(() => {
  const q = query.value.trim().toLowerCase()
  if (!q) return jumpItems.value
  return jumpItems.value.filter(it => it.label.toLowerCase().includes(q) || it.hint.toLowerCase().includes(q))
})
function openLauncher() { launcherOpen.value = true; query.value = '' }
function closeLauncher() { launcherOpen.value = false }

function onKey(e: KeyboardEvent) {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); if (launcherOpen.value) closeLauncher(); else openLauncher() }
  else if (e.key === 'Escape') closeLauncher()
}
onMounted(() => window.addEventListener('keydown', onKey))
onUnmounted(() => window.removeEventListener('keydown', onKey))
</script>

<template>
  <div class="kanri-shell">
    <!-- permanent scope rail -->
    <nav class="kanri-rail" :aria-label="t('kanri.shell.hybridShell.railAriaLabel')">
      <button
        class="kanri-rail-mark" :class="{ on: shell.level === 'global' }"
        :title="t('kanri.shell.hybridShell.railHouseTitle')" data-testid="kanri-rail-house"
        @click="goHouse"
      >さ</button>

      <div class="kanri-rail-div"></div>

      <button
        v-for="s in spaces" :key="s.slug"
        class="kanri-rail-space" :class="{ on: shell.level === 'space' && s.slug === shell.space }"
        :title="s.name" :data-testid="`kanri-rail-space-${s.slug}`"
        @click="goSpace(s.slug)"
      >
        <span v-if="shell.level === 'space' && s.slug === shell.space" class="kanri-rail-ind"></span>
        {{ spaceInitial(s) }}
      </button>

      <button class="kanri-rail-add" :title="t('kanri.shell.hybridShell.railNewSpaceTitle')" data-testid="kanri-rail-new"><span class="i-carbon-add"></span></button>

      <div class="kanri-rail-foot">
        <button
          class="kanri-rail-gear" :title="themeTitle"
          data-testid="kanri-rail-theme" @click="cycleMode"
        ><span :class="themeIcon"></span></button>
        <button
          class="kanri-rail-gear" :class="{ on: $route.path.startsWith('/admin/settings') }"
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
        <div class="kanri-head-top">
          <div class="kanri-ctx">
            <template v-if="shell.level === 'space' && activeSpace">
              <span class="kanri-ctx-glyph">{{ spaceInitial(activeSpace) }}</span>
              <div class="kanri-ctx-text">
                <div class="kanri-ctx-title-row">
                  <h1 class="kanri-ctx-title">{{ activeSpace.name }}</h1>
                  <span class="kanri-kind">{{ activeSpace.space_type }}</span>
                  <span v-if="roleChip" class="kanri-role" data-testid="kanri-role-chip">{{ roleChip }}</span>
                </div>
                <div class="kanri-ctx-sub">{{ activeSpace.description || '\u00A0' }}</div>
              </div>
            </template>
            <template v-else-if="shell.level === 'account'">
              <span class="kanri-ctx-glyph">{{ accountInitial }}</span>
              <div class="kanri-ctx-text">
                <h1 class="kanri-ctx-title">{{ t('kanri.shell.hybridShell.ctxAccountTitle') }}</h1>
                <div class="kanri-ctx-sub">{{ t('kanri.shell.hybridShell.ctxAccountSub') }}</div>
              </div>
            </template>
            <template v-else>
              <span class="kanri-ctx-glyph kanri-ctx-mark">さ</span>
              <div class="kanri-ctx-text">
                <h1 class="kanri-ctx-title">{{ t('kanri.shell.hybridShell.ctxInstanceTitle') }}</h1>
                <div class="kanri-ctx-sub">{{ t('kanri.shell.hybridShell.ctxInstanceSub') }}</div>
              </div>
            </template>
          </div>

          <button
            class="kanri-jump"
            data-testid="kanri-jump"
            :aria-label="t('kanri.shell.hybridShell.jumpLabel')"
            :title="t('kanri.shell.hybridShell.jumpLabel')"
            @click="openLauncher"
          >
            <span class="i-carbon-search"></span>
            <span class="kanri-jump-label">{{ t('kanri.shell.hybridShell.jumpLabel') }}</span>
            <kbd class="kanri-kbd">Ctrl K</kbd>
          </button>
        </div>

        <!-- domain tabs -->
        <nav class="kanri-tabs" :aria-label="t('kanri.shell.hybridShell.tabsAriaLabel')">
          <button
            v-for="tab in shell.tabs" :key="tab.id"
            class="kanri-tab" :class="{ on: shell.domain === tab.id }"
            :data-testid="`kanri-tab-${tab.id}`"
            @click="goDomain(tab)"
          ><span :class="tab.icon"></span>{{ tab.label }}</button>
        </nav>
      </header>

      <!-- body: grouped sub-nav + the routed page -->
      <div class="kanri-body">
        <nav v-if="shell.subnav.length" class="kanri-subnav" :aria-label="t('kanri.shell.hybridShell.subnavAriaLabel')">
          <template v-for="g in shell.subnav" :key="g.title">
            <div class="kanri-subnav-sec">{{ g.title }}</div>
            <button
              v-for="v in g.views" :key="v.id"
              class="kanri-subnav-item" :class="{ on: shell.view === v.id }"
              :data-testid="`kanri-view-${v.id}`"
              @click="goView(v.path)"
            ><span :class="v.icon"></span>{{ v.label }}</button>
          </template>
        </nav>
        <main class="kanri-surface" :class="{ 'own-scroll': $route.meta.ownScroll }"><RouterView /></main>
      </div>
    </div>

    <!-- account-menu click-away scrim -->
    <div v-if="acctMenuOpen" class="kanri-acct-scrim" @click="acctMenuOpen = false"></div>

    <!-- ⌘K launcher -->
    <div v-if="launcherOpen" class="kanri-launcher-scrim" @click="closeLauncher">
      <div class="kanri-launcher" @click.stop>
        <div class="kanri-launcher-input">
          <span class="i-carbon-search"></span>
          <input
            v-model="query" autofocus
            :placeholder="t('kanri.shell.hybridShell.launcherPlaceholder')" data-testid="kanri-launcher-input"
          />
          <kbd class="kanri-kbd">esc</kbd>
        </div>
        <div class="kanri-launcher-list">
          <button
            v-for="it in filteredJump" :key="it.id"
            class="kanri-launcher-row" @click="it.go"
          >
            <span class="kanri-launcher-glyph">{{ it.kind === 'house' ? 'さ' : it.label.charAt(0).toUpperCase() }}</span>
            <span class="kanri-launcher-label">{{ it.label }}</span>
            <span class="kanri-launcher-hint">{{ it.hint }}</span>
          </button>
          <div v-if="!filteredJump.length" class="kanri-launcher-empty">{{ t('kanri.shell.hybridShell.launcherEmpty', { query }) }}</div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.kanri-shell {
  height: 100vh;
  display: flex;
  background: var(--admin-bg);
  color: var(--admin-fg);
  font-family: ui-sans-serif, system-ui, sans-serif;
}

/* ---- scope rail ---- */
.kanri-rail {
  width: 66px; flex-shrink: 0;
  background: #0d2240;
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
  color: var(--admin-accent); font-weight: 600;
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

/* ---- body + sub-nav + surface ---- */
.kanri-body { display: flex; flex: 1; min-height: 0; }
.kanri-subnav { width: 208px; flex: 0 0 208px; border-right: 1px solid var(--admin-border);
  background: var(--admin-surface); padding: 12px 10px; overflow: auto; }
.kanri-subnav-sec { font-size: 10px; text-transform: uppercase; letter-spacing: .08em;
  color: var(--admin-muted); margin: 14px 8px 6px; }
.kanri-subnav-sec:first-child { margin-top: 4px; }
.kanri-subnav-item { display: flex; align-items: center; gap: 9px; width: 100%;
  padding: 7px 9px; border: 0; border-radius: 7px; background: transparent;
  color: var(--admin-fg); font: inherit; font-size: 13px; cursor: pointer; text-align: left; }
.kanri-subnav-item:hover { background: var(--admin-accent-soft); }
.kanri-subnav-item.on { background: var(--admin-accent-soft); color: var(--admin-accent); font-weight: 600; }
.kanri-surface { flex: 1; min-height: 0; overflow: auto; }
/* own-scroll pages (editors, the media grid) root themselves on a
   `flex-1 … overflow-*` element, so the surface must be a flex column with a
   bounded height — otherwise flex-1 collapses, the page's inner scroll never
   activates, and this overflow:hidden surface just clips the overflow. */
.kanri-surface.own-scroll { overflow: hidden; display: flex; flex-direction: column; }

/* ---- launcher ---- */
.kanri-launcher-scrim {
  position: fixed; inset: 0; background: rgba(13,34,64,.18); backdrop-filter: blur(3px);
  z-index: 60; display: flex; align-items: flex-start; justify-content: center; padding-top: 12vh;
}
.kanri-launcher {
  width: min(560px, 92vw); background: var(--admin-surface);
  border: 1px solid var(--admin-border); border-radius: 14px;
  box-shadow: 0 30px 80px rgba(13,34,64,.3); overflow: hidden;
}
.kanri-launcher-input { display: flex; align-items: center; gap: 12px; padding: 16px 20px; border-bottom: 1px solid var(--admin-border); }
.kanri-launcher-input input { flex: 1; border: none; outline: none; background: transparent; font-size: 16px; color: var(--admin-fg); }
.kanri-launcher-list { max-height: 46vh; overflow: auto; padding: 8px; }
.kanri-launcher-row {
  width: 100%; display: flex; align-items: center; gap: 12px; padding: 9px 12px;
  border-radius: 7px; background: transparent; border: none; cursor: pointer; text-align: left;
}
.kanri-launcher-row:hover { background: var(--admin-accent-soft); }
.kanri-launcher-glyph {
  width: 24px; height: 24px; border-radius: 5px; background: var(--admin-accent-soft);
  display: flex; align-items: center; justify-content: center; font-size: 13px; color: var(--admin-accent);
}
.kanri-launcher-label { flex: 1; font-size: 14.5px; }
.kanri-launcher-hint { font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 10px; color: var(--admin-muted); }
.kanri-launcher-empty { padding: 28px; text-align: center; color: var(--admin-muted); }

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

/* The permanent 66px scope rail remains the stable way to switch contexts.
   Below tablet width the two secondary navigation bands flow above the
   routed surface instead of consuming another fixed 208px column. */
@media (max-width: 760px) {
  .kanri-head { padding-inline: 12px; }
  .kanri-head-top { gap: 8px; }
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
    overscroll-behavior-inline: contain;
    scrollbar-width: thin;
  }
  .kanri-tab { flex: 0 0 auto; }

  .kanri-body {
    flex-direction: column;
    min-width: 0;
  }
  .kanri-subnav {
    width: auto;
    flex: 0 0 auto;
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 7px 8px;
    overflow-x: auto;
    overflow-y: hidden;
    overscroll-behavior-inline: contain;
    scrollbar-width: thin;
    border-right: 0;
    border-bottom: 1px solid var(--admin-border);
  }
  .kanri-subnav-sec {
    flex: 0 0 auto;
    margin: 0 4px 0 8px;
  }
  .kanri-subnav-sec:first-child { margin-top: 0; }
  .kanri-subnav-item {
    flex: 0 0 auto;
    width: auto;
    white-space: nowrap;
  }
  .kanri-surface { min-width: 0; }
}
</style>
