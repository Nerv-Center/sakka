<script setup lang="ts">
// The audit surface for a theme's per-scope token overrides: how the site-wide
// default and each space have deviated from the base, with entry points to edit
// or reset each scope. Data comes from GET /themes/{slug}/overrides in one read;
// "Edit" deep-links to the theme editor pre-set to that scope (?scope=).
import { ref, computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  getThemeOverrides, putThemeTokens,
  type ThemeOverrides, type ThemeScopeOverrides,
} from '@/api/client'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'

const route = useRoute()
const router = useRouter()
const slug = computed(() => String(route.params.slug || ''))

const data = ref<ThemeOverrides | null>(null)
const error = ref('')
const resetting = ref('')

const { loading } = usePageLoad(async () => {
  data.value = await getThemeOverrides(slug.value)
}, error)

// The site-wide (default-scope) override layer that every space inherits.
const defaultOverrides = computed<Record<string, string>>(
  () => data.value?.scopes.find(s => s.scope === 'default')?.overrides ?? {},
)
// Effective site-wide values = theme base ⊕ default-scope overrides.
const effectiveDefault = computed<Record<string, string>>(() => ({
  ...(data.value?.base ?? {}),
  ...defaultOverrides.value,
}))

/** What a scope inherits before its own overrides apply (resolution: base → default → scope). */
function baseline(scope: string): Record<string, string> {
  return scope === 'default' ? (data.value?.base ?? {}) : effectiveDefault.value
}

function isColor(path: string, val: string): boolean {
  return path.startsWith('color.') || /^(#|rgb|hsl)/i.test(val)
}
function shortToken(path: string): string {
  return path.includes('.') ? path.split('.').slice(1).join('.') : path
}

interface Deviation { path: string; from: string; to: string; color: boolean }
function deviations(s: ThemeScopeOverrides): Deviation[] {
  const bl = baseline(s.scope)
  return Object.entries(s.overrides)
    .map(([path, to]) => ({ path, from: bl[path] ?? '', to, color: isColor(path, to) }))
    .sort((a, b) => a.path.localeCompare(b.path))
}

const iconFor: Record<string, string> = {
  site: 'i-carbon-earth',
  homepage: 'i-carbon-home',
  space: 'i-carbon-cube',
}

const counts = computed(() => {
  const scopes = data.value?.scopes ?? []
  return {
    customized: scopes.filter(s => Object.keys(s.overrides).length > 0).length,
    spaces: scopes.filter(s => s.kind === 'space').length,
  }
})

const basePalette = computed(() =>
  Object.entries(data.value?.base ?? {})
    .filter(([p, v]) => isColor(p, v))
    .slice(0, 6),
)

// Compare matrix: every token overridden somewhere, across base + each scope.
const matrixTokens = computed<string[]>(() => {
  const set = new Set<string>()
  for (const s of data.value?.scopes ?? []) {
    for (const k of Object.keys(s.overrides)) set.add(k)
  }
  return [...set].sort()
})
function cell(s: ThemeScopeOverrides, path: string): { val: string; override: boolean } {
  if (path in s.overrides) return { val: s.overrides[path], override: true }
  return { val: baseline(s.scope)[path] ?? '', override: false }
}

function edit(scope: string) {
  router.push(`/admin/themes/${slug.value}?scope=${encodeURIComponent(scope)}`)
}

async function resetScope(s: ThemeScopeOverrides) {
  if (!confirm(`Reset ${s.name}? This clears its token overrides (it reverts to inherited values).`)) return
  resetting.value = s.scope
  error.value = ''
  try {
    await putThemeTokens(slug.value, { light: {}, dark: {} }, s.scope)
    data.value = await getThemeOverrides(slug.value)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to reset scope')
  } finally {
    resetting.value = ''
  }
}
</script>

<template>
  <PageHeader :title="`Customizations · ${slug}`">
    <template #actions>
      <router-link :to="`/themes/${slug}`" class="btn-secondary flex items-center gap-1.5 no-underline">
        <div class="i-carbon-edit text-base"></div>
        Open editor
      </router-link>
      <router-link to="/themes" class="btn-secondary flex items-center gap-1.5 no-underline">
        <div class="i-carbon-arrow-left text-base"></div>
        Themes
      </router-link>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" text="Loading customizations..." />

    <template v-else-if="data">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Summary -->
      <div class="flex items-center gap-4 mb-5">
        <div class="flex items-center gap-2">
          <span class="text-[10px] uppercase tracking-wider text-gray-400 font-semibold">Base</span>
          <span
            v-for="[p, v] in basePalette"
            :key="p"
            class="w-5 h-5 rounded border border-black/10"
            :style="{ background: v }"
            :title="shortToken(p)"
          ></span>
        </div>
        <div class="ml-auto text-sm text-gray-500">
          <b class="text-gray-900">{{ counts.spaces }}</b> {{ counts.spaces === 1 ? 'space' : 'spaces' }}
          · {{ counts.customized }} customized
        </div>
      </div>

      <!-- Deviations by scope -->
      <div class="cmap-card mb-6">
        <div class="cmap-sec">Site-wide <span class="cmap-hint">— the default-theme mutation; applies to every space on this theme</span></div>
        <template v-for="s in data.scopes" :key="s.scope">
          <div v-if="s.kind !== 'space'" class="scope-row" :class="{ 'scope-row-site': s.scope === 'default' }">
            <div class="scope-ident">
              <div class="scope-ico" :class="s.kind"><div :class="iconFor[s.kind]"></div></div>
              <div>
                <div class="scope-nm">{{ s.name }}</div>
                <div class="scope-sub">scope <span class="pill">{{ s.scope }}</span></div>
              </div>
            </div>
            <div class="devs">
              <template v-if="deviations(s).length">
                <span v-for="d in deviations(s)" :key="d.path" class="dev">
                  <span class="tk">{{ shortToken(d.path) }}</span>
                  <template v-if="d.color">
                    <span class="sw" :style="{ background: d.from }"></span>
                    <span class="ar">→</span>
                    <span class="sw" :style="{ background: d.to }"></span>
                  </template>
                  <template v-else>
                    <span class="old">{{ d.from || '—' }}</span><span class="ar">→</span><span class="new">{{ d.to }}</span>
                  </template>
                </span>
              </template>
              <span v-else class="inherits"><span class="ar2">↳</span> No overrides</span>
            </div>
            <div class="scope-actions">
              <span class="count" :class="{ zero: !deviations(s).length }">{{ deviations(s).length }}</span>
              <button v-if="deviations(s).length" class="btn-ghost" :disabled="resetting === s.scope" @click="resetScope(s)">
                {{ resetting === s.scope ? '…' : 'Reset' }}
              </button>
              <button class="btn-edit" @click="edit(s.scope)">Edit</button>
            </div>
          </div>
        </template>

        <div class="cmap-sec">Per space <span class="cmap-hint">— how each space deviates from base ⊕ site-wide</span></div>
        <div v-for="s in data.scopes.filter(x => x.kind === 'space')" :key="s.scope" class="scope-row">
          <div class="scope-ident">
            <div class="scope-ico space"><div class="i-carbon-cube"></div></div>
            <div>
              <div class="scope-nm">{{ s.name }}</div>
              <div class="scope-sub">scope <span class="pill">{{ s.scope }}</span></div>
            </div>
          </div>
          <div class="devs">
            <template v-if="deviations(s).length">
              <span v-for="d in deviations(s)" :key="d.path" class="dev">
                <span class="tk">{{ shortToken(d.path) }}</span>
                <template v-if="d.color">
                  <span class="sw" :style="{ background: d.from }"></span>
                  <span class="ar">→</span>
                  <span class="sw" :style="{ background: d.to }"></span>
                </template>
                <template v-else>
                  <span class="old">{{ d.from || '—' }}</span><span class="ar">→</span><span class="new">{{ d.to }}</span>
                </template>
              </span>
            </template>
            <span v-else class="inherits"><span class="ar2">↳</span> Inherits theme defaults</span>
          </div>
          <div class="scope-actions">
            <span class="count" :class="{ zero: !deviations(s).length }">{{ deviations(s).length }}</span>
            <button v-if="deviations(s).length" class="btn-ghost" :disabled="resetting === s.scope" @click="resetScope(s)">
              {{ resetting === s.scope ? '…' : 'Reset' }}
            </button>
            <button class="btn-edit" @click="edit(s.scope)">{{ deviations(s).length ? 'Edit' : 'Customize' }}</button>
          </div>
        </div>
      </div>

      <!-- Compare matrix -->
      <div v-if="matrixTokens.length" class="cmap-card">
        <div class="cmap-sec">Compare <span class="cmap-hint">— every deviated token across scopes (unchanged tokens hidden)</span></div>
        <div class="matrix-wrap">
          <table class="matrix">
            <thead>
              <tr>
                <th class="tok">Token</th>
                <th class="base-col">Base</th>
                <th v-for="s in data.scopes" :key="s.scope">{{ s.name }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="path in matrixTokens" :key="path">
                <td class="tok">{{ shortToken(path) }}</td>
                <td class="base-col">
                  <span class="mcell">
                    <span v-if="isColor(path, data.base[path] ?? '')" class="sw" :style="{ background: data.base[path] }"></span>
                    {{ data.base[path] ?? '—' }}
                  </span>
                </td>
                <td v-for="s in data.scopes" :key="s.scope">
                  <span class="mcell" :class="cell(s, path).override ? 'ov' : 'inh'">
                    <template v-if="cell(s, path).override">
                      <span v-if="isColor(path, cell(s, path).val)" class="sw" :style="{ background: cell(s, path).val }"></span>
                      {{ cell(s, path).val }}
                    </template>
                    <template v-else>↑</template>
                  </span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
        <p class="legend">
          <span class="lg ov">overridden here</span>
          <span class="lg inh">↑ inherits</span>
          Resolution: <code>base → site-wide → space</code>, nearest wins.
        </p>
      </div>
    </template>
  </div>
</template>

<style scoped>
.cmap-card { background: #fff; border: 1px solid #e5e7eb; border-radius: 12px; overflow: hidden; }
.cmap-sec { font-size: 0.62rem; text-transform: uppercase; letter-spacing: 0.09em; color: #9ca3af; font-weight: 700; padding: 0.9rem 1.2rem 0.2rem; }
.cmap-hint { text-transform: none; letter-spacing: 0; font-weight: 400; color: #c0c5ce; }

.scope-row { display: flex; align-items: center; gap: 1rem; padding: 0.75rem 1.2rem; border-top: 1px solid #f3f4f6; }
.scope-row:hover { background: #fafbff; }
.scope-row-site { background: #fbfaff; }
.scope-ident { width: 200px; min-width: 200px; display: flex; align-items: center; gap: 0.6rem; }
.scope-ico { width: 30px; height: 30px; border-radius: 8px; display: flex; align-items: center; justify-content: center; font-size: 0.95rem; flex-shrink: 0; }
.scope-ico.site { background: #eef2ff; color: #6366f1; }
.scope-ico.homepage { background: #ecfeff; color: #0891b2; }
.scope-ico.space { background: #f1f5f9; color: #475569; }
.scope-nm { font-size: 0.82rem; font-weight: 600; color: #1f2937; }
.scope-sub { font-size: 0.62rem; color: #9ca3af; margin-top: 0.05rem; }
.scope-sub .pill { background: #f3f4f6; color: #6b7280; border-radius: 8px; padding: 0.02rem 0.32rem; font-family: ui-monospace, monospace; }

.devs { flex: 1; display: flex; flex-wrap: wrap; gap: 0.4rem; align-items: center; min-height: 30px; }
.dev { display: inline-flex; align-items: center; gap: 0.35rem; background: #fff; border: 1px solid #e5e7eb; border-radius: 7px; padding: 0.2rem 0.5rem; font-size: 0.68rem; color: #374151; }
.dev .tk { color: #9ca3af; }
.dev .ar { color: #cbd5e1; }
.dev .sw { width: 14px; height: 14px; border-radius: 4px; border: 1px solid rgba(0,0,0,0.12); }
.dev .old { color: #b6bcc6; text-decoration: line-through; font-family: ui-monospace, monospace; }
.dev .new { color: #1f2937; font-weight: 600; font-family: ui-monospace, monospace; }
.inherits { font-size: 0.7rem; color: #9ca3af; font-style: italic; display: flex; align-items: center; gap: 0.4rem; }
.inherits .ar2 { color: #22c55e; font-style: normal; }

.scope-actions { display: flex; align-items: center; gap: 0.4rem; }
.count { font-size: 0.62rem; font-weight: 700; color: #4338ca; background: #eef2ff; border-radius: 10px; padding: 0.1rem 0.45rem; }
.count.zero { color: #9ca3af; background: #f3f4f6; }
.btn-edit { font-size: 0.68rem; font-weight: 600; border-radius: 6px; padding: 0.3rem 0.7rem; cursor: pointer; border: none; background: #6366f1; color: #fff; }
.btn-ghost { font-size: 0.68rem; font-weight: 600; border-radius: 6px; padding: 0.3rem 0.7rem; cursor: pointer; background: #fff; border: 1px solid #e5e7eb; color: #6b7280; }
.btn-ghost:hover { border-color: #d1d5db; color: #374151; }
.btn-ghost:disabled { opacity: 0.5; cursor: default; }

.matrix-wrap { overflow-x: auto; padding: 0.3rem 0.4rem 0.6rem; }
table.matrix { border-collapse: collapse; width: 100%; font-size: 0.7rem; }
table.matrix th, table.matrix td { padding: 0.5rem 0.6rem; text-align: center; border-bottom: 1px solid #f3f4f6; white-space: nowrap; }
table.matrix th { color: #6b7280; font-weight: 700; }
table.matrix th.tok, table.matrix td.tok { text-align: left; font-weight: 600; color: #4b5563; font-family: ui-monospace, monospace; min-width: 120px; }
.base-col { color: #9ca3af; }
.mcell { display: inline-flex; align-items: center; gap: 0.35rem; padding: 0.2rem 0.42rem; border-radius: 6px; font-family: ui-monospace, monospace; }
.mcell .sw { width: 13px; height: 13px; border-radius: 3px; border: 1px solid rgba(0,0,0,0.12); }
.mcell.ov { background: #eef2ff; color: #4338ca; font-weight: 600; box-shadow: inset 0 0 0 1px #c7d2fe; }
.mcell.inh { color: #d1d5db; }

.legend { display: flex; gap: 1.2rem; align-items: center; font-size: 0.66rem; color: #6b7280; padding: 0.4rem 1.2rem 1rem; }
.legend .lg { display: inline-flex; align-items: center; gap: 0.3rem; }
.legend .lg.ov::before { content: ''; width: 12px; height: 12px; border-radius: 3px; background: #eef2ff; box-shadow: inset 0 0 0 1px #c7d2fe; }
.legend code { font-family: ui-monospace, monospace; background: #f3f4f6; padding: 0.05rem 0.3rem; border-radius: 4px; }
</style>
