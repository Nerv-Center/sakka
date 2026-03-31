<script setup lang="ts">
import { ref, reactive, onMounted, onUnmounted, watchEffect } from 'vue'
import { useRoute } from 'vue-router'
import { listAllPosts, listSpaces } from '@/api/client'
import type { PostEntry, SpaceInfo } from '@/api/types'
import CommandPalette from '@/components/CommandPalette.vue'
import { useAuth } from '@/composables/useAuth'
import { STORAGE_KEYS } from '@/utils/storage-keys'

const route = useRoute()
const { user, logout } = useAuth()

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

const navSections = [
  { items: [
    { to: '/dashboard', label: 'Dashboard', icon: 'i-carbon-dashboard' },
  ]},
  { label: 'Content', items: [
    { to: '/posts',   label: 'Posts',   icon: 'i-carbon-document' },
    { to: '/media',   label: 'Media',   icon: 'i-carbon-image' },
    { to: '/library', label: 'Library', icon: 'i-carbon-catalog' },
    { to: '/spaces',  label: 'Spaces',  icon: 'i-carbon-categories' },
    { to: '/trash',   label: 'Trash',   icon: 'i-carbon-trash-can' },
  ]},
  { label: 'Appearance', items: [
    { to: '/home-sections', label: 'Home',       icon: 'i-carbon-home' },
    { to: '/themes',        label: 'Themes',     icon: 'i-carbon-paint-brush' },
    { to: '/layout',        label: 'Layout',     icon: 'i-carbon-grid' },
    { to: '/components',    label: 'Components', icon: 'i-carbon-settings-adjust' },
    { to: '/snippets',      label: 'Snippets',   icon: 'i-carbon-terminal' },
    { to: '/contacts',       label: 'Contacts',   icon: 'i-carbon-email' },
  ]},
  { label: 'Configure', items: [
    { to: '/settings',       label: 'Settings',       icon: 'i-carbon-settings' },
    { to: '/users',          label: 'Users',           icon: 'i-carbon-user-multiple' },
    { to: '/invitations',    label: 'Invitations',    icon: 'i-carbon-send-alt' },
    { to: '/bot-protection', label: 'Bot Protection', icon: 'i-carbon-bot' },
    { to: '/firewall',       label: 'Firewall',       icon: 'i-carbon-security' },
    { to: '/audit',          label: 'Audit Log',      icon: 'i-carbon-activity' },
  ]},
]

function isActive(path: string): boolean {
  return route.path === path || route.path.startsWith(path + '/')
}

// ── Sidebar accordion ──────────────────────────────────────────────────────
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

function isSectionOpen(section: typeof navSections[number]): boolean {
  if (!section.label) return true // Dashboard (no label) always open
  // Auto-expand if current route is in this section
  if (section.items.some(item => isActive(item.to))) return true
  return !collapsed[section.label]
}
</script>

<template>
  <div class="h-screen flex overflow-hidden">
    <!-- Sidebar -->
    <aside class="w-55 bg-[#1a1a2e] text-[#a0a3b1] flex flex-col shrink-0">
      <div class="px-5 pt-5 pb-4 text-lg font-bold text-white tracking-wide flex items-center gap-2">
        <span class="w-2 h-2 rounded-full bg-indigo-500"></span>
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
              v-for="item in section.items"
              :key="item.to"
              :to="item.to"
              class="flex items-center gap-2.5 px-2.5 py-2 rounded-md text-sm no-underline transition-colors"
              :class="[
                isActive(item.to)
                  ? 'bg-indigo-500/15 text-white'
                  : 'text-[#a0a3b1] hover:bg-white/8 hover:text-gray-300'
              ]"
            >
              <div :class="item.icon" class="text-lg op-70"></div>
              {{ item.label }}
            </RouterLink>
          </template>
        </div>
      </nav>

      <!-- Bottom: view site + user info + logout -->
      <div class="p-3 border-t border-white/8 space-y-1">
        <a
          href="/"
          target="_blank"
          class="flex items-center gap-2.5 px-2.5 py-2 rounded-md text-sm text-[#a0a3b1] no-underline hover:bg-white/8 hover:text-gray-300 transition-colors"
        >
          <div class="i-carbon-launch text-lg op-70"></div>
          View Site
        </a>

        <RouterLink
          v-if="user"
          to="/profile"
          class="flex items-center gap-2.5 px-2.5 py-2 rounded-md text-sm no-underline transition-colors"
          :class="isActive('/profile') ? 'bg-indigo-500/15 text-white' : 'text-[#a0a3b1] hover:bg-white/8 hover:text-gray-300'"
        >
          <div class="i-carbon-user text-lg op-70"></div>
          <span class="flex-1 truncate">{{ user.display_name ?? user.username }}</span>
          <span class="text-[0.6rem] bg-white/10 text-white/40 px-1.5 py-0.5 rounded font-mono">
            {{ user.role }}
          </span>
        </RouterLink>

        <button
          class="w-full flex items-center gap-2.5 px-2.5 py-2 rounded-md text-sm text-[#a0a3b1] bg-transparent border-none cursor-pointer hover:bg-white/8 hover:text-red-400 transition-colors"
          @click="logout"
        >
          <div class="i-carbon-logout text-lg op-70"></div>
          Sign out
        </button>
      </div>
    </aside>

    <!-- Main content area -->
    <main class="flex-1 flex flex-col overflow-hidden min-w-0 bg-[#f4f5f7]">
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
