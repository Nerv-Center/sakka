<script setup lang="ts">
import { ref, reactive, computed, onMounted, onUnmounted, watchEffect } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { listAllPosts, listSpaces } from '@/api/client'
import type { PostEntry, SpaceInfo } from '@/api/types'
import CommandPalette from '@/components/CommandPalette.vue'
import { useAuth } from '@/composables/useAuth'
import { STORAGE_KEYS } from '@/utils/storage-keys'

const route = useRoute()
const { t } = useI18n()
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

// ── Theme workspace detection ────────────────────────────────────────────────
// When the route matches /themes/:slug/*, show workspace sub-pages in sidebar
const activeThemeSlug = computed(() => {
  const m = route.path.match(/^\/themes\/([^/]+)\/(style|components|portal)/)
  return m ? m[1] : null
})

const appearanceItems = computed(() => {
  const slug = activeThemeSlug.value
  if (slug) {
    // Inside theme workspace — show back link + sub-pages + global items
    return [
      { to: '/themes',                    label: t('nav.themes'), icon: 'i-carbon-arrow-left' },
      { to: `/themes/${slug}/style`,      label: 'Style',      icon: 'i-carbon-paint-brush', indent: true },
      { to: `/themes/${slug}/components`, label: 'Components',  icon: 'i-carbon-settings-adjust', indent: true },
      { to: `/themes/${slug}/portal`,     label: 'Portal',      icon: 'i-carbon-home', indent: true },
      { to: '/layout',                    label: t('nav.layout'),   icon: 'i-carbon-grid' },
      { to: '/snippets',                  label: t('nav.snippets'), icon: 'i-carbon-terminal' },
      { to: '/contacts',                  label: t('nav.contacts'), icon: 'i-carbon-email' },
      { to: '/pages',                      label: 'Pages',           icon: 'i-carbon-document-blank' },
    ]
  }
  // Not in workspace — show flat list
  return [
    { to: '/themes',   label: t('nav.themes'),   icon: 'i-carbon-paint-brush' },
    { to: '/layout',   label: t('nav.layout'),   icon: 'i-carbon-grid' },
    { to: '/snippets', label: t('nav.snippets'), icon: 'i-carbon-terminal' },
    { to: '/contacts', label: t('nav.contacts'), icon: 'i-carbon-email' },
    { to: '/pages',    label: 'Pages',            icon: 'i-carbon-document-blank' },
  ]
})

const navSections = computed(() => [
  { items: [
    { to: '/dashboard', label: t('nav.dashboard'), icon: 'i-carbon-dashboard' },
  ]},
  { label: t('nav.content'), items: [
    { to: '/posts',   label: t('nav.posts'),   icon: 'i-carbon-document' },
    { to: '/media',   label: t('nav.media'),   icon: 'i-carbon-image' },
    { to: '/library', label: t('nav.library'), icon: 'i-carbon-catalog' },
    { to: '/spaces',  label: t('nav.spaces'),  icon: 'i-carbon-categories' },
    { to: '/trash',   label: t('nav.trash'),   icon: 'i-carbon-trash-can' },
  ]},
  { label: t('nav.appearance'), items: appearanceItems.value },
  { label: t('nav.configure'), items: [
    { to: '/settings',       label: t('nav.settings'),       icon: 'i-carbon-settings' },
    { to: '/users',          label: t('nav.users'),           icon: 'i-carbon-user-multiple' },
    { to: '/invitations',    label: t('nav.invitations'),    icon: 'i-carbon-send-alt' },
    { to: '/bot-protection', label: t('nav.bot_protection'), icon: 'i-carbon-bot' },
    { to: '/firewall',       label: t('nav.firewall'),       icon: 'i-carbon-security' },
    { to: '/audit',          label: t('nav.audit_log'),      icon: 'i-carbon-activity' },
  ]},
])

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
            <!-- Theme name indicator (when inside workspace) -->
            <div
              v-if="section.label === t('nav.appearance') && activeThemeSlug"
              class="flex items-center gap-2 px-2.5 py-1.5 ml-5 text-sm text-indigo-300 font-semibold"
            >
              <span class="w-1.5 h-1.5 rounded-full bg-indigo-400"></span>
              {{ activeThemeSlug }}
            </div>
            <RouterLink
              v-for="item in section.items"
              :key="item.to"
              :to="item.to"
              class="flex items-center gap-2.5 py-2 rounded-md text-sm no-underline transition-colors"
              :class="[
                isActive(item.to)
                  ? 'bg-indigo-500/15 text-white'
                  : 'text-[#a0a3b1] hover:bg-white/8 hover:text-gray-300',
                (item as any).indent ? 'pl-5 pr-2.5' : 'px-2.5',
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
