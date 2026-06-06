<script setup lang="ts">
/**
 * Next-Gen Hybrid Shell — scope-primary navigation (Discord/VSCode shape).
 *
 * Permanent scope rail (spaces) + a global "house" tier reached from the
 * Sakka mark + domain tabs within a space + a ⌘K launcher. This is the
 * realization of the scope-primary north star; built behind the flagged
 * `/ng` route, parallel to the shipping admin, in the current admin
 * aesthetic (the paper/serif repaint is a later pass).
 *
 * Slice 1: shell skeleton — rail (real spaces), house/space levels, domain
 * tabs, context header with the real per-space role chip, a minimal ⌘K
 * jump launcher. Panels are placeholders until slice 2.
 */
import { ref, computed, watch, onMounted, onUnmounted } from 'vue'
import { useRouter } from 'vue-router'
import { listSpaces, getMySpacePermission } from '@/api/client'
import type { SpaceInfo, MySpacePermission } from '@/api/types'
import { useAuth } from '@/composables/useAuth'
import { useAdminTheme } from '@/composables/useAdminTheme'
import HomePanel from './panels/HomePanel.vue'
import OverviewPanel from './panels/OverviewPanel.vue'
import PostsPanel from './panels/PostsPanel.vue'
import MediaPanel from './panels/MediaPanel.vue'
import SettingsPanel from './panels/SettingsPanel.vue'
import SpacesPanel from './panels/SpacesPanel.vue'
import WritePanel from './panels/WritePanel.vue'

const { user } = useAuth()
const router = useRouter()

type Level = 'global' | 'space'
const level = ref<Level>('global')
const spaceSlug = ref<string | null>(null)
const gView = ref('home')
const sView = ref('overview')
const launcherOpen = ref(false)

const spaces = ref<SpaceInfo[]>([])
const loadingSpaces = ref(true)
onMounted(async () => {
  try { spaces.value = await listSpaces() }
  finally { loadingSpaces.value = false }
})

const activeSpace = computed(() => spaces.value.find(s => s.slug === spaceSlug.value) || null)
const isAdmin = computed(() => user.value?.role === 'admin')

// Per-space role for the header chip + tab gating. Refetched on space change.
const spacePerm = ref<MySpacePermission | null>(null)
watch(spaceSlug, async (slug) => {
  spacePerm.value = null
  if (!slug) return
  try { spacePerm.value = await getMySpacePermission(slug) }
  catch { spacePerm.value = null }
}, { immediate: true })

const roleChip = computed(() => {
  if (spacePerm.value?.role) return spacePerm.value.role
  if (isAdmin.value) return 'site admin'
  return null
})
const canWriteActive = computed(() => spacePerm.value?.can_write || isAdmin.value)
const canManageActive = computed(() => isAdmin.value || spacePerm.value?.role === 'space-admin')

interface Tab { id: string; label: string; icon: string; adminOnly?: boolean; needsWrite?: boolean }
const SPACE_TABS: Tab[] = [
  { id: 'overview', label: 'Overview', icon: 'i-carbon-dashboard' },
  { id: 'posts',    label: 'Posts',    icon: 'i-carbon-document' },
  { id: 'media',    label: 'Media',    icon: 'i-carbon-image' },
  { id: 'write',    label: 'Write',    icon: 'i-carbon-edit', needsWrite: true },
  { id: 'settings', label: 'Settings', icon: 'i-carbon-settings' },
]
const GLOBAL_TABS: Tab[] = [
  { id: 'home',     label: 'Home',      icon: 'i-carbon-home' },
  { id: 'posts',    label: 'All posts', icon: 'i-carbon-document' },
  { id: 'media',    label: 'All media', icon: 'i-carbon-image' },
  { id: 'spaces',   label: 'Spaces',    icon: 'i-carbon-categories' },
  { id: 'settings', label: 'Settings',  icon: 'i-carbon-settings', adminOnly: true },
]

const currentTabs = computed<Tab[]>(() =>
  level.value === 'space'
    ? SPACE_TABS.filter(t => !t.needsWrite || canWriteActive.value)
    : GLOBAL_TABS.filter(t => !t.adminOnly || isAdmin.value),
)
const currentView = computed(() => (level.value === 'space' ? sView.value : gView.value))

function goHouse() { level.value = 'global'; gView.value = 'home' }
function goSpace(slug: string) { spaceSlug.value = slug; level.value = 'space'; sView.value = 'overview' }
function goSettings() { router.push('/admin/settings') }
function selectTab(id: string) {
  if (level.value === 'space') { sView.value = id; return }
  // The house "Settings" is the site console — the real admin settings page.
  if (id === 'settings') { router.push('/admin/settings'); return }
  gView.value = id
}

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
  themeMode.value === 'auto' ? `Theme: Auto (currently ${resolvedMode.value})` : `Theme: ${themeMode.value}`)
function cycleMode() {
  const order = ['auto', 'light', 'dark'] as const
  setMode(order[(order.indexOf(themeMode.value) + 1) % order.length])
}

// ⌘K launcher ---------------------------------------------------------------
const query = ref('')
interface JumpItem { kind: 'house' | 'space'; id: string; label: string; hint: string; go: () => void }
const jumpItems = computed<JumpItem[]>(() => {
  const items: JumpItem[] = []
  for (const t of GLOBAL_TABS) {
    if (t.adminOnly && !isAdmin.value) continue
    items.push({ kind: 'house', id: 'g-' + t.id, label: t.label, hint: 'the house', go: () => { closeLauncher(); if (t.id === 'settings') { router.push('/admin/settings'); return } goHouse(); gView.value = t.id } })
  }
  for (const s of spaces.value) {
    items.push({ kind: 'space', id: s.slug, label: s.name, hint: '/' + s.slug, go: () => { goSpace(s.slug); closeLauncher() } })
  }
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
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); launcherOpen.value ? closeLauncher() : openLauncher() }
  else if (e.key === 'Escape') closeLauncher()
}
onMounted(() => window.addEventListener('keydown', onKey))
onUnmounted(() => window.removeEventListener('keydown', onKey))
</script>

<template>
  <div class="ng-shell">
    <!-- permanent scope rail -->
    <nav class="ng-rail" aria-label="Spaces">
      <button
        class="ng-rail-mark" :class="{ on: level === 'global' }"
        title="The house — everything" data-testid="ng-rail-house"
        @click="goHouse"
      >さ</button>

      <div class="ng-rail-div"></div>

      <button
        v-for="s in spaces" :key="s.slug"
        class="ng-rail-space" :class="{ on: level === 'space' && s.slug === spaceSlug }"
        :title="s.name" :data-testid="`ng-rail-space-${s.slug}`"
        @click="goSpace(s.slug)"
      >
        <span v-if="level === 'space' && s.slug === spaceSlug" class="ng-rail-ind"></span>
        {{ spaceInitial(s) }}
      </button>

      <button class="ng-rail-add" title="New space" data-testid="ng-rail-new"><span class="i-carbon-add"></span></button>

      <div class="ng-rail-foot">
        <button
          class="ng-rail-gear" :title="themeTitle"
          data-testid="ng-rail-theme" @click="cycleMode"
        ><span :class="themeIcon"></span></button>
        <button
          class="ng-rail-gear" :class="{ on: level === 'global' && gView === 'settings' }"
          title="Site settings" data-testid="ng-rail-settings"
          @click="goSettings"
        ><span class="i-carbon-settings"></span></button>
        <button
          class="ng-rail-acct" :title="`${user?.username || 'Account'} — profile & sign out`"
          data-testid="ng-rail-account" @click="router.push('/profile')"
        >{{ accountInitial }}</button>
      </div>
    </nav>

    <!-- main column -->
    <div class="ng-main">
      <!-- context header band -->
      <header class="ng-head">
        <div class="ng-head-top">
          <div class="ng-ctx">
            <template v-if="level === 'space' && activeSpace">
              <span class="ng-ctx-glyph">{{ spaceInitial(activeSpace) }}</span>
              <div class="ng-ctx-text">
                <div class="ng-ctx-title-row">
                  <h1 class="ng-ctx-title">{{ activeSpace.name }}</h1>
                  <span class="ng-kind">{{ activeSpace.space_type }}</span>
                  <span v-if="roleChip" class="ng-role" data-testid="ng-role-chip">{{ roleChip }}</span>
                </div>
                <div class="ng-ctx-sub">{{ activeSpace.description || ' ' }}</div>
              </div>
            </template>
            <template v-else>
              <span class="ng-ctx-glyph ng-ctx-mark">さ</span>
              <div class="ng-ctx-text">
                <h1 class="ng-ctx-title">The house</h1>
                <div class="ng-ctx-sub">Everything, across every room.</div>
              </div>
            </template>
          </div>

          <button class="ng-jump" data-testid="ng-jump" @click="openLauncher">
            <span class="i-carbon-search"></span>
            <span class="ng-jump-label">Jump to anything</span>
            <kbd class="ng-kbd">Ctrl K</kbd>
          </button>
        </div>

        <!-- domain tabs -->
        <nav class="ng-tabs" aria-label="Domains">
          <button
            v-for="t in currentTabs" :key="t.id"
            class="ng-tab" :class="{ on: currentView === t.id }"
            :data-testid="`ng-tab-${t.id}`"
            @click="selectTab(t.id)"
          >
            <span :class="t.icon"></span>{{ t.label }}
          </button>
        </nav>
      </header>

      <!-- surface -->
      <main class="ng-surface">
        <HomePanel
          v-if="level === 'global' && gView === 'home'"
          :spaces="spaces"
          @open-space="goSpace"
        />
        <OverviewPanel
          v-else-if="level === 'space' && sView === 'overview' && activeSpace"
          :space="activeSpace"
          :role="spacePerm?.role ?? null"
          :can-write="canWriteActive"
          @open-tab="selectTab"
        />
        <PostsPanel
          v-else-if="level === 'space' && sView === 'posts' && activeSpace"
          :scope="activeSpace"
          :can-write="canWriteActive"
        />
        <PostsPanel
          v-else-if="level === 'global' && gView === 'posts'"
          :scope="null"
          :can-write="false"
        />
        <MediaPanel
          v-else-if="level === 'space' && sView === 'media' && activeSpace"
          :scope="activeSpace"
        />
        <MediaPanel
          v-else-if="level === 'global' && gView === 'media'"
          :scope="null"
        />
        <WritePanel
          v-else-if="level === 'space' && sView === 'write' && activeSpace"
          :space="activeSpace"
        />
        <SettingsPanel
          v-else-if="level === 'space' && sView === 'settings' && activeSpace"
          :space="activeSpace"
          :can-manage="canManageActive"
        />
        <SpacesPanel
          v-else-if="level === 'global' && gView === 'spaces'"
          :spaces="spaces"
          @open-space="goSpace"
        />
        <!-- remaining views land in slice 3+ -->
        <div v-else class="ng-placeholder" data-testid="ng-surface">
          <div class="ng-ph-scope">
            {{ level === 'space' ? (activeSpace?.name || spaceSlug) : 'The house' }}
            <span class="ng-ph-sep">/</span>
            {{ currentView }}
          </div>
          <p class="ng-ph-note">
            <template v-if="level === 'space' && currentView === 'settings'">
              Members &amp; space settings — wires to the shipped manage view in slice 3.
            </template>
            <template v-else-if="currentView === 'posts'">
              Scope-aware posts list ({{ level === 'space' ? 'this space' : 'all spaces' }}) — slice 3.
            </template>
            <template v-else>
              Panel scaffolding. Real content lands in the next slice.
            </template>
          </p>
        </div>
      </main>
    </div>

    <!-- ⌘K launcher -->
    <div v-if="launcherOpen" class="ng-launcher-scrim" @click="closeLauncher">
      <div class="ng-launcher" @click.stop>
        <div class="ng-launcher-input">
          <span class="i-carbon-search"></span>
          <input
            ref="qref" v-model="query" autofocus
            placeholder="Jump to a room or a view…" data-testid="ng-launcher-input"
          />
          <kbd class="ng-kbd">esc</kbd>
        </div>
        <div class="ng-launcher-list">
          <button
            v-for="it in filteredJump" :key="it.id"
            class="ng-launcher-row" @click="it.go"
          >
            <span class="ng-launcher-glyph">{{ it.kind === 'house' ? 'さ' : it.label.charAt(0).toUpperCase() }}</span>
            <span class="ng-launcher-label">{{ it.label }}</span>
            <span class="ng-launcher-hint">{{ it.hint }}</span>
          </button>
          <div v-if="!filteredJump.length" class="ng-launcher-empty">Nothing matches “{{ query }}”.</div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.ng-shell {
  height: 100vh;
  display: flex;
  background: var(--admin-bg);
  color: var(--admin-fg);
  font-family: ui-sans-serif, system-ui, sans-serif;
}

/* ---- scope rail ---- */
.ng-rail {
  width: 66px; flex-shrink: 0;
  background: #0d2240;
  display: flex; flex-direction: column; align-items: center;
  padding: 12px 0; gap: 6px;
}
.ng-rail-mark {
  width: 42px; height: 42px; border-radius: 11px; border: none; cursor: pointer;
  margin-bottom: 4px; font-size: 18px; font-weight: 500;
  background: rgba(255,255,255,.08); color: #fff;
  display: flex; align-items: center; justify-content: center;
}
.ng-rail-mark.on { background: #fff; color: #0d2240; }
.ng-rail-div { width: 24px; height: 1px; background: rgba(255,255,255,.14); margin: 2px 0 4px; }
.ng-rail-space {
  position: relative;
  width: 42px; height: 42px; border-radius: 11px; border: none; cursor: pointer;
  font-size: 16px; font-weight: 600;
  background: rgba(255,255,255,.06); color: #e7eef8;
  display: flex; align-items: center; justify-content: center;
  transition: background .14s, border-radius .14s;
}
.ng-rail-space:hover { background: rgba(255,255,255,.16); border-radius: 13px; }
.ng-rail-space.on { background: #fff; color: var(--admin-accent); }
.ng-rail-ind {
  position: absolute; left: -12px; top: 50%; transform: translateY(-50%);
  width: 3px; height: 22px; border-radius: 2px; background: #fff;
}
.ng-rail-add {
  width: 42px; height: 42px; border-radius: 11px; margin-top: 2px; cursor: pointer;
  border: 1px dashed rgba(255,255,255,.25); background: transparent;
  color: rgba(255,255,255,.6); font-size: 16px;
  display: flex; align-items: center; justify-content: center;
}
.ng-rail-foot { margin-top: auto; display: flex; flex-direction: column; align-items: center; gap: 8px; }
.ng-rail-gear {
  width: 38px; height: 38px; border-radius: 10px; border: none; cursor: pointer;
  background: transparent; color: rgba(255,255,255,.7); font-size: 15px;
  display: flex; align-items: center; justify-content: center;
}
.ng-rail-gear.on { background: #fff; color: #0d2240; }
.ng-rail-acct {
  width: 32px; height: 32px; border-radius: 50%;
  background: var(--admin-accent); color: #fff;
  display: flex; align-items: center; justify-content: center;
  font-size: 13px; font-weight: 600;
}

/* ---- main column ---- */
.ng-main { flex: 1; min-width: 0; display: flex; flex-direction: column; }
.ng-head {
  background: var(--admin-surface);
  border-bottom: 1px solid var(--admin-border);
  padding: 0 24px;
}
.ng-head-top { display: flex; align-items: flex-start; justify-content: space-between; padding-top: 14px; gap: 16px; }
.ng-ctx { display: flex; align-items: center; gap: 13px; padding-bottom: 13px; min-width: 0; }
.ng-ctx-glyph {
  width: 36px; height: 36px; border-radius: 8px; flex-shrink: 0;
  background: var(--admin-accent-soft); border: 1px solid var(--admin-border);
  color: var(--admin-accent); font-weight: 600;
  display: flex; align-items: center; justify-content: center; font-size: 17px;
}
.ng-ctx-mark { background: var(--admin-accent); color: #fff; border: none; }
.ng-ctx-text { min-width: 0; }
.ng-ctx-title-row { display: flex; align-items: center; gap: 9px; }
.ng-ctx-title { font-size: 19px; font-weight: 600; letter-spacing: -0.01em; margin: 0; }
.ng-kind {
  font-size: 9px; letter-spacing: .12em; text-transform: uppercase;
  color: var(--admin-muted); border: 1px solid var(--admin-border);
  border-radius: 3px; padding: 2px 7px; background: var(--admin-surface);
}
.ng-role {
  font-size: 8.5px; letter-spacing: .12em; text-transform: uppercase;
  color: var(--admin-accent); border: 1px solid var(--admin-border);
  border-radius: 999px; padding: 2px 8px;
}
.ng-ctx-sub { font-size: 13px; color: var(--admin-muted); margin-top: 2px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ng-jump {
  display: flex; align-items: center; gap: 10px; flex-shrink: 0; margin-top: 6px;
  background: var(--admin-accent-soft); border: 1px solid var(--admin-border);
  border-radius: 999px; padding: 6px 12px 6px 14px; cursor: pointer; color: var(--admin-muted);
}
.ng-jump:hover { border-color: var(--admin-accent); }
.ng-jump-label { font-size: 13px; }
.ng-kbd {
  font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 9px; letter-spacing: .08em;
  border: 1px solid var(--admin-border); border-radius: 4px; padding: 1px 5px; opacity: .7;
}
.ng-tabs { display: flex; gap: 4px; }
.ng-tab {
  display: flex; align-items: center; gap: 8px; background: transparent; border: none; cursor: pointer;
  padding: 9px 13px 12px; margin-bottom: -1px;
  font-size: 10.5px; letter-spacing: .13em; text-transform: uppercase;
  color: var(--admin-muted); border-bottom: 2px solid transparent;
}
.ng-tab:hover { color: var(--admin-fg); }
.ng-tab.on { color: var(--admin-accent); border-bottom-color: var(--admin-accent); }

/* ---- surface ---- */
.ng-surface { flex: 1; min-height: 0; overflow: auto; }
.ng-placeholder { padding: 40px 28px; }
.ng-ph-scope {
  font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 11px;
  letter-spacing: .08em; text-transform: uppercase; color: var(--admin-accent);
}
.ng-ph-sep { opacity: .4; margin: 0 6px; }
.ng-ph-note { font-size: 14px; color: var(--admin-muted); margin-top: 10px; }

/* ---- launcher ---- */
.ng-launcher-scrim {
  position: fixed; inset: 0; background: rgba(13,34,64,.18); backdrop-filter: blur(3px);
  z-index: 60; display: flex; align-items: flex-start; justify-content: center; padding-top: 12vh;
}
.ng-launcher {
  width: min(560px, 92vw); background: var(--admin-surface);
  border: 1px solid var(--admin-border); border-radius: 14px;
  box-shadow: 0 30px 80px rgba(13,34,64,.3); overflow: hidden;
}
.ng-launcher-input { display: flex; align-items: center; gap: 12px; padding: 16px 20px; border-bottom: 1px solid var(--admin-border); }
.ng-launcher-input input { flex: 1; border: none; outline: none; background: transparent; font-size: 16px; color: var(--admin-fg); }
.ng-launcher-list { max-height: 46vh; overflow: auto; padding: 8px; }
.ng-launcher-row {
  width: 100%; display: flex; align-items: center; gap: 12px; padding: 9px 12px;
  border-radius: 7px; background: transparent; border: none; cursor: pointer; text-align: left;
}
.ng-launcher-row:hover { background: var(--admin-accent-soft); }
.ng-launcher-glyph {
  width: 24px; height: 24px; border-radius: 5px; background: var(--admin-accent-soft);
  display: flex; align-items: center; justify-content: center; font-size: 13px; color: var(--admin-accent);
}
.ng-launcher-label { flex: 1; font-size: 14.5px; }
.ng-launcher-hint { font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 10px; color: var(--admin-muted); }
.ng-launcher-empty { padding: 28px; text-align: center; color: var(--admin-muted); }
</style>
