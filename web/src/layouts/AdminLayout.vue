<script setup lang="ts">
import { useRoute } from 'vue-router'

const route = useRoute()

const navItems = [
  { to: '/dashboard', label: 'Dashboard', icon: 'i-carbon-dashboard' },
  { to: '/content',   label: 'Content',   icon: 'i-carbon-document' },
  { to: '/media',     label: 'Media',     icon: 'i-carbon-image' },
]

const configItems = [
  { to: '/settings', label: 'Settings', icon: 'i-carbon-settings' },
]

function isActive(path: string): boolean {
  return route.path === path || route.path.startsWith(path + '/')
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

      <nav class="px-3 flex-1">
        <div class="mb-1">
          <RouterLink
            v-for="item in navItems"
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
        </div>

        <div class="mb-1">
          <div class="text-[0.65rem] uppercase tracking-widest text-white/30 px-2.5 pt-4 pb-1.5">
            Configure
          </div>
          <RouterLink
            v-for="item in configItems"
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
        </div>
      </nav>

      <div class="p-3 border-t border-white/8">
        <a
          href="/"
          target="_blank"
          class="flex items-center gap-2.5 px-2.5 py-2 rounded-md text-sm text-[#a0a3b1] no-underline hover:bg-white/8 hover:text-gray-300 transition-colors"
        >
          <div class="i-carbon-launch text-lg op-70"></div>
          View Site
        </a>
      </div>
    </aside>

    <!-- Main content area -->
    <main class="flex-1 flex flex-col overflow-hidden min-w-0 bg-[#f4f5f7]">
      <RouterView :key="route.fullPath" />
    </main>
  </div>
</template>
