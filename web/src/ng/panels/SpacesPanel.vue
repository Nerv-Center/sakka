<script setup lang="ts">
/**
 * House "Spaces" tab — the all-spaces overview (the "all servers" view).
 * A card per space → drill into it. Admins get a link to the full admin
 * spaces manager (create/configure/delete). Reuses the shell's already-
 * loaded spaces; loads posts only for the per-space counts.
 */
import { ref, computed, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { listAllPosts } from '@/api/client'
import type { SpaceInfo, PostEntry } from '@/api/types'
import { useAuth } from '@/composables/useAuth'

const props = defineProps<{ spaces: SpaceInfo[] }>()
const emit = defineEmits<{ openSpace: [slug: string] }>()

const router = useRouter()
const { user } = useAuth()
const isAdmin = computed(() => user.value?.role === 'admin')

const posts = ref<PostEntry[]>([])
onMounted(async () => { try { posts.value = await listAllPosts() } catch { /* counts optional */ } })
const countBySpace = computed(() => {
  const m: Record<string, number> = {}
  for (const p of posts.value) m[p.space] = (m[p.space] || 0) + 1
  return m
})
</script>

<template>
  <div class="spaces">
    <div class="spaces-head">
      <div class="col-label">All spaces</div>
      <button v-if="isAdmin" class="np" @click="router.push('/admin/spaces')">
        <span class="i-carbon-settings-adjust"></span> Manage spaces
      </button>
    </div>

    <div v-if="!spaces.length" class="muted">No spaces yet.</div>
    <div v-else class="grid">
      <button
        v-for="s in spaces" :key="s.slug"
        class="card" :data-testid="`spaces-card-${s.slug}`"
        @click="emit('openSpace', s.slug)"
      >
        <span class="glyph">{{ (s.name || s.slug).charAt(0).toUpperCase() }}</span>
        <span class="body">
          <span class="row1">
            <span class="name">{{ s.name }}</span>
            <span class="kind">{{ s.space_type }}</span>
          </span>
          <span class="desc">{{ s.description || ' ' }}</span>
          <span class="count">{{ countBySpace[s.slug] || 0 }} posts</span>
        </span>
      </button>
    </div>
  </div>
</template>

<style scoped>
.spaces { padding: 28px; max-width: 1100px; }
.spaces-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 14px; }
.col-label {
  font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 10px;
  letter-spacing: .18em; text-transform: uppercase; color: var(--admin-muted);
}
.np {
  display: inline-flex; align-items: center; gap: 6px;
  background: var(--admin-accent); color: var(--admin-accent-fg); border: none; border-radius: 999px;
  padding: 7px 14px; cursor: pointer; font-size: 12px; font-weight: 500;
}
.np:hover { filter: brightness(1.06); }
.muted { color: var(--admin-muted); font-size: 13px; }
.grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr)); gap: 12px; }
.card {
  display: flex; align-items: flex-start; gap: 12px; text-align: left;
  background: var(--admin-surface); border: 1px solid var(--admin-border);
  border-radius: 10px; padding: 14px; cursor: pointer;
}
.card:hover { border-color: var(--admin-accent); }
.glyph {
  width: 40px; height: 40px; border-radius: 9px; flex-shrink: 0;
  background: var(--admin-accent-soft); border: 1px solid var(--admin-border);
  color: var(--admin-accent); font-weight: 600;
  display: flex; align-items: center; justify-content: center; font-size: 17px;
}
.body { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
.row1 { display: flex; align-items: center; gap: 8px; }
.name { font-size: 14.5px; font-weight: 500; color: var(--admin-fg); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.kind {
  font-size: 8.5px; letter-spacing: .12em; text-transform: uppercase; color: var(--admin-muted);
  border: 1px solid var(--admin-border); border-radius: 3px; padding: 1px 6px;
}
.desc { font-size: 12.5px; color: var(--admin-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.count { font-size: 11px; color: var(--admin-muted); margin-top: 2px; }
</style>
