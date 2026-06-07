<script setup lang="ts">
import { ref, reactive, computed } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import BundleSwitcher from '@/components/BundleSwitcher.vue'
import { useAuth } from '@/composables/useAuth'
import { useBundle } from '@/composables/useBundle'
import { useCommandPalette } from '@/composables/useCommandPalette'
import { atoms } from '@/atoms'
import type { Atom, AtomCategory } from '@/atom-types'
import { STORAGE_KEYS } from '@/utils/storage-keys'

const route = useRoute()
const { t } = useI18n()
const { user, logout } = useAuth()
const { activeBundle, activeBundleId } = useBundle()

// Command palette state lives in useCommandPalette (App.vue mounts the
// component + binds Ctrl/Cmd+K globally so it's available in bare-layout
// routes like the editor too). Sidebar search button reuses the same open().
const { open: openPalette } = useCommandPalette()

// ── Role check for atom visibility ───────────────────────────────────────────
//
// Per the locked RBAC model the system tier is binary: `admin` or `user`
// (everything else). Editorial roles (reader/author/editor/space-admin) live
// at the per-space layer and are NOT system-tier decisions.
//
// Atom `requiredRole` values:
//   'admin' → visible only to system admins
//   'user'  → visible to any authenticated user (including legacy role names)
//
// Legacy 5-tier role names that may still appear in user.role during the
// migration period ('author', 'editor', 'moderator', 'viewer') are all
// treated as 'user' — they are not admin.
function userMeetsRole(userRole: string | undefined, requiredRole: string): boolean {
  if (requiredRole === 'admin') {
    return userRole === 'admin'
  }
  // 'user' or any other requiredRole → any authenticated user passes
  return userRole !== undefined && userRole !== null && userRole !== ''
}

// ── Atoms in the current bundle, filtered by user role ─────────────────────
const visibleAtoms = computed<Atom[]>(() => {
  const bundle = activeBundle.value
  if (!bundle) return []
  const atomMap = new Map(atoms.map(a => [a.id, a]))
  return bundle.atoms
    .map(id => atomMap.get(id))
    .filter((a): a is Atom => !!a)
    .filter(a => userMeetsRole(user.value?.role, a.requiredRole))
})

// ── Group visible atoms by category for sidebar sections ───────────────────
const CATEGORY_LABELS: Record<AtomCategory, string | null> = {
  system: null,        // no section header (Dashboard alone)
  content: 'nav.content',
  appearance: 'nav.appearance',
  configure: 'nav.configure',
}

interface NavSection {
  label: string | null
  category: AtomCategory
  atoms: Atom[]
}

const navSections = computed<NavSection[]>(() => {
  const order: AtomCategory[] = ['system', 'content', 'appearance', 'configure']
  return order
    .map(category => ({
      label: CATEGORY_LABELS[category] ? t(CATEGORY_LABELS[category]!) : null,
      category,
      atoms: visibleAtoms.value.filter(a => a.category === category),
    }))
    .filter(s => s.atoms.length > 0)
})

function atomPath(atom: Atom): string {
  return `/${activeBundleId.value}/${atom.id}`
}

function isActive(path: string): boolean {
  return route.path === path || route.path.startsWith(path + '/')
}

// ── Sidebar accordion collapse state ───────────────────────────────────────
const STORAGE_KEY = STORAGE_KEYS.NAV_COLLAPSED

function loadCollapsed(): Record<string, boolean> {
  try { return JSON.parse(localStorage.getItem(STORAGE_KEY) || '{}') }
  catch { return {} }
}

const collapsed = reactive<Record<string, boolean>>(loadCollapsed())

function toggleSection(label: string) {
  collapsed[label] = !collapsed[label]
  localStorage.setItem(STORAGE_KEY, JSON.stringify(collapsed))
}

function isSectionOpen(section: NavSection): boolean {
  if (!section.label) return true
  if (section.atoms.some(a => isActive(atomPath(a)))) return true
  return !collapsed[section.label]
}
</script>

<template>
  <div class="h-screen flex overflow-hidden">
    <!-- Sidebar -->
    <aside class="w-55 bg-[#1a1a2e] text-[#a0a3b1] flex flex-col shrink-0">
      <div class="px-5 pt-5 pb-3 text-lg font-bold text-white tracking-wide flex items-center gap-2">
        <span class="w-2 h-2 rounded-full bg-admin-accent"></span>
        Sakka
      </div>

      <!-- Search / command palette trigger -->
      <div class="px-3 pb-2">
        <button
          class="w-full flex items-center gap-2.5 px-2.5 py-2 rounded-md text-sm text-[#a0a3b1] bg-transparent border-none cursor-pointer hover:bg-white/8 hover:text-gray-300 transition-colors"
          @click="openPalette"
        >
          <div class="i-carbon-search text-lg op-70"></div>
          <span class="flex-1 text-left">Search</span>
          <kbd class="text-[0.6rem] bg-white/10 text-white/40 px-1.5 py-0.5 rounded font-mono leading-none">Ctrl K</kbd>
        </button>
      </div>

      <!-- Bundle switcher (admin only) -->
      <div class="px-3 pb-2">
        <BundleSwitcher />
      </div>

      <nav class="px-3 flex-1 overflow-y-auto scrollbar-dark">
        <div v-for="(section, i) in navSections" :key="i" class="mb-1">
          <button
            v-if="section.label"
            class="w-full flex items-center justify-between text-[0.65rem] uppercase tracking-widest text-white/30 px-2.5 pt-4 pb-1.5 bg-transparent border-none cursor-pointer hover:text-white/50 transition-colors"
            @click="toggleSection(section.label!)"
          >
            {{ section.label }}
            <div
              class="i-carbon-chevron-down text-[0.55rem] transition-transform duration-200"
              :class="{ 'rotate-[-90deg]': !isSectionOpen(section) }"
            ></div>
          </button>
          <template v-if="isSectionOpen(section)">
            <RouterLink
              v-for="atom in section.atoms"
              :key="atom.id"
              :to="atomPath(atom)"
              class="flex items-center gap-2.5 px-2.5 py-2 rounded-md text-sm no-underline transition-colors"
              :class="isActive(atomPath(atom))
                ? 'bg-admin-rail-accent-soft text-white'
                : 'text-[#a0a3b1] hover:bg-white/8 hover:text-gray-300'"
            >
              <div :class="atom.icon" class="text-lg op-70"></div>
              {{ t(atom.label) }}
            </RouterLink>
          </template>
        </div>
      </nav>

      <!-- View public site -->
      <a
        href="/"
        target="_blank"
        rel="noopener"
        class="mx-3 mt-2 px-2.5 py-2 rounded-md text-sm no-underline text-[#a0a3b1] hover:bg-white/8 hover:text-gray-300 transition-colors flex items-center gap-2.5"
      >
        <div class="i-carbon-launch text-lg op-70"></div>
        <span>View Site</span>
      </a>

      <!-- User profile -->
      <RouterLink
        v-if="user"
        to="/profile"
        class="flex items-center gap-2.5 mx-3 mt-1 mb-2 px-2.5 py-2 rounded-md text-sm no-underline text-[#a0a3b1] hover:bg-white/8 hover:text-gray-300 transition-colors"
      >
        <div class="i-carbon-user text-lg op-70"></div>
        <span class="flex-1">{{ user.display_name || user.username }}</span>
        <span class="text-[0.55rem] bg-white/10 text-white/40 px-1.5 py-0.5 rounded">{{ user.role }}</span>
      </RouterLink>

      <button
        class="mx-3 mb-3 px-2.5 py-2 rounded-md text-sm bg-transparent border-none cursor-pointer text-[#a0a3b1] hover:bg-white/8 hover:text-gray-300 transition-colors flex items-center gap-2.5"
        @click="logout"
      >
        <div class="i-carbon-logout text-lg op-70"></div>
        Sign out
      </button>
    </aside>

    <!-- Main content. The layout owns the scroll container by default, so a
         page can't break by forgetting to add its own. Pages that manage their
         own scroll (editors with fixed headers, sticky-preview layouts) set
         `meta.ownScroll` and render flush instead. -->
    <main class="flex-1 flex flex-col overflow-hidden bg-admin-bg">
      <div v-if="!route.meta.ownScroll" class="flex-1 overflow-y-auto">
        <RouterView />
      </div>
      <RouterView v-else />
    </main>

  </div>
</template>
