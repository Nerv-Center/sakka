<script setup lang="ts">
import { ref, reactive, computed, onMounted, onUnmounted } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { listAllPosts, listSpaces } from '@/api/client'
import type { PostEntry, SpaceInfo } from '@/api/types'
import CommandPalette from '@/components/CommandPalette.vue'
import BundleSwitcher from '@/components/BundleSwitcher.vue'
import { useAuth } from '@/composables/useAuth'
import { useBundle } from '@/composables/useBundle'
import { atoms } from '@/atoms'
import type { Atom, AtomCategory } from '@/atom-types'
import { STORAGE_KEYS } from '@/utils/storage-keys'

const route = useRoute()
const { t } = useI18n()
const { user, logout } = useAuth()
const { activeBundle, activeBundleId } = useBundle()

// ── Command palette ────────────────────────────────────────────────────────
const paletteOpen = ref(false)
const palettePosts = ref<PostEntry[]>([])
const paletteSpaces = ref<SpaceInfo[]>([])
let paletteLoaded = false

async function openPalette() {
  if (!paletteLoaded) {
    const [p, s] = await Promise.all([listAllPosts(), listSpaces()])
    palettePosts.value = p
    paletteSpaces.value = s
    paletteLoaded = true
  }
  paletteOpen.value = true
}

function handleGlobalKey(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.key === 'k') {
    e.preventDefault()
    paletteOpen.value ? (paletteOpen.value = false) : openPalette()
  }
}

onMounted(() => document.addEventListener('keydown', handleGlobalKey))
onUnmounted(() => document.removeEventListener('keydown', handleGlobalKey))

// ── Role hierarchy for atom visibility filtering ───────────────────────────
const ROLE_RANK: Record<string, number> = {
  viewer: 0, author: 1, editor: 2, moderator: 3, admin: 4,
}

function userMeetsRole(userRole: string | undefined, requiredRole: string): boolean {
  const u = ROLE_RANK[userRole ?? ''] ?? -1
  const r = ROLE_RANK[requiredRole] ?? 99
  return u >= r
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
        <span class="w-2 h-2 rounded-full bg-indigo-500"></span>
        Sakka
      </div>

      <!-- Bundle switcher -->
      <div class="px-3 pb-2">
        <BundleSwitcher />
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
                ? 'bg-indigo-500/15 text-white'
                : 'text-[#a0a3b1] hover:bg-white/8 hover:text-gray-300'"
            >
              <div :class="atom.icon" class="text-lg op-70"></div>
              {{ t(atom.label) }}
            </RouterLink>
          </template>
        </div>
      </nav>

      <!-- View public site -->
      <RouterLink
        to="/"
        class="mx-3 mt-2 px-2.5 py-2 rounded-md text-sm no-underline text-[#a0a3b1] hover:bg-white/8 hover:text-gray-300 transition-colors flex items-center gap-2.5"
      >
        <div class="i-carbon-launch text-lg op-70"></div>
        <span>View Site</span>
      </RouterLink>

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

    <!-- Main content -->
    <main class="flex-1 flex flex-col overflow-hidden bg-gray-50">
      <RouterView />
    </main>

    <CommandPalette
      v-if="paletteOpen"
      :posts="palettePosts"
      :spaces="paletteSpaces"
      @close="paletteOpen = false"
    />
  </div>
</template>
