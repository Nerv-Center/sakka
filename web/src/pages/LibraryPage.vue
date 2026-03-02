<script setup lang="ts">
import { ref, computed, onMounted, watch } from 'vue'
import {
  listLibModules, updateLibModule, deleteLibModule,
  listBundles, searchPackages, freezeBundle,
} from '../api/client'
import type { LibModule, BundleInfo, PackageInfo } from '../api/types'
import PageHeader from '../components/ui/PageHeader.vue'
import ErrorBanner from '../components/ui/ErrorBanner.vue'
import SectionCard from '../components/ui/SectionCard.vue'
import SearchSelect from '../components/SearchSelect.vue'
import BundleCard from '../components/library/BundleCard.vue'
import PackageCard from '../components/library/PackageCard.vue'

// --- State ---
const tab = ref<'modules' | 'browse'>('modules')
const modules = ref<LibModule[]>([])
const showNewModule = ref(false)
const newModuleName = ref('')
const creating = ref(false)
const deleting = ref('')
const loading = ref(true)
const error = ref('')

// Browse tab state
const bundles = ref<BundleInfo[]>([])
const packages = ref<PackageInfo[]>([])
const packageCategories = ref<string[]>([])
const packageTotal = ref(0)
const packagePage = ref(1)
const packagePerPage = 24
const searchQuery = ref('')
const categoryFilter = ref('')
const browseLoading = ref(false)
const browseError = ref('')
const browseLoaded = ref(false)
const installingSlug = ref('')

const installedNames = computed(() => new Set(modules.value.map(m => m.name)))

const totalPages = computed(() => Math.max(1, Math.ceil(packageTotal.value / packagePerPage)))

const totalExports = computed(() => modules.value.reduce((sum, m) => sum + m.exports.length, 0))

// --- Load modules ---
onMounted(async () => {
  try {
    modules.value = await listLibModules()
  } catch (e: any) {
    error.value = e.message || 'Failed to load library'
  } finally {
    loading.value = false
  }
})

// --- My Modules logic ---

function slugify(name: string): string {
  return name
    .toLowerCase()
    .replace(/[^a-z0-9-]/g, '-')
    .replace(/-+/g, '-')
    .replace(/^-|-$/g, '')
}

async function handleCreate() {
  const slug = slugify(newModuleName.value.trim())
  if (!slug) return
  creating.value = true
  error.value = ''
  try {
    const starter = `// ${slug}.typ — reusable Typst module\n// Import in posts: #import "${slug}.typ": example\n\n#let example() = [Hello from ${slug}!]\n`
    const mod = await updateLibModule(slug, starter)
    modules.value.push({
      name: mod.name,
      filename: mod.filename,
      exports: mod.exports,
    })
    modules.value.sort((a, b) => a.name.localeCompare(b.name))
    newModuleName.value = ''
    showNewModule.value = false
  } catch (e: any) {
    error.value = e.message || 'Failed to create module'
  } finally {
    creating.value = false
  }
}

async function handleDelete(name: string) {
  if (!confirm(`Delete module "${name}.typ"? Posts importing it will break.`)) return
  deleting.value = name
  error.value = ''
  try {
    await deleteLibModule(name)
    modules.value = modules.value.filter(m => m.name !== name)
  } catch (e: any) {
    error.value = e.message || 'Failed to delete module'
  } finally {
    deleting.value = ''
  }
}

// --- Browse tab logic ---

async function loadBrowse() {
  if (browseLoaded.value) return
  browseLoading.value = true
  browseError.value = ''
  try {
    const [b, p] = await Promise.all([
      listBundles(),
      searchPackages({ per_page: packagePerPage }),
    ])
    bundles.value = b
    packages.value = p.packages
    packageCategories.value = p.categories
    packageTotal.value = p.total
    packagePage.value = p.page
    browseLoaded.value = true
  } catch (e: any) {
    browseError.value = e.message || 'Failed to load packages'
  } finally {
    browseLoading.value = false
  }
}

// Debounced search
let searchTimer: ReturnType<typeof setTimeout> | null = null

watch(searchQuery, () => {
  if (searchTimer) clearTimeout(searchTimer)
  searchTimer = setTimeout(() => {
    packagePage.value = 1
    fetchPackages()
  }, 300)
})

watch(categoryFilter, () => {
  packagePage.value = 1
  fetchPackages()
})

async function fetchPackages() {
  browseLoading.value = true
  browseError.value = ''
  try {
    const res = await searchPackages({
      q: searchQuery.value || undefined,
      category: categoryFilter.value || undefined,
      page: packagePage.value,
      per_page: packagePerPage,
    })
    packages.value = res.packages
    packageTotal.value = res.total
    packagePage.value = res.page
  } catch (e: any) {
    browseError.value = e.message || 'Failed to search packages'
  } finally {
    browseLoading.value = false
  }
}

function prevPage() {
  if (packagePage.value > 1) {
    packagePage.value--
    fetchPackages()
  }
}

function nextPage() {
  if (packagePage.value < totalPages.value) {
    packagePage.value++
    fetchPackages()
  }
}

// --- Install logic ---

function generateTemplate(name: string, version: string, description: string): string {
  return `// ${name}.typ — installed from @preview/${name}:${version}\n// ${description}\n// Edit to customize which functions you re-export.\n\n#import "@preview/${name}:${version}": *\n`
}

async function installBundle(bundle: BundleInfo) {
  installingSlug.value = bundle.slug
  browseError.value = ''
  try {
    const mod = await updateLibModule(bundle.slug, bundle.template)
    const idx = modules.value.findIndex(m => m.name === bundle.slug)
    if (idx >= 0) {
      modules.value[idx] = { name: mod.name, filename: mod.filename, exports: mod.exports }
    } else {
      modules.value.push({ name: mod.name, filename: mod.filename, exports: mod.exports })
      modules.value.sort((a, b) => a.name.localeCompare(b.name))
    }
    // Update bundle state in the ref
    const b = bundles.value.find(b => b.slug === bundle.slug)
    if (b) {
      b.installed = true
      b.installed_version = bundle.version
      b.update_available = false
    }
  } catch (e: any) {
    browseError.value = e.message || 'Failed to install bundle'
  } finally {
    installingSlug.value = ''
  }
}

async function handleFreeze(bundle: BundleInfo, frozen: boolean) {
  browseError.value = ''
  try {
    await freezeBundle(bundle.slug, frozen)
    const b = bundles.value.find(b => b.slug === bundle.slug)
    if (b) b.frozen = frozen
  } catch (e: any) {
    browseError.value = e.message || 'Failed to update freeze status'
  }
}

async function installPackage(pkg: PackageInfo) {
  installingSlug.value = pkg.name
  browseError.value = ''
  try {
    const template = generateTemplate(pkg.name, pkg.version, pkg.description)
    const mod = await updateLibModule(pkg.name, template)
    modules.value.push({
      name: mod.name,
      filename: mod.filename,
      exports: mod.exports,
    })
    modules.value.sort((a, b) => a.name.localeCompare(b.name))
    pkg.installed = true
  } catch (e: any) {
    browseError.value = e.message || 'Failed to install package'
  } finally {
    installingSlug.value = ''
  }
}

// Switch to browse tab loads data lazily
watch(tab, (v) => {
  if (v === 'browse') loadBrowse()
})

const categoryOptions = computed(() =>
  [{ name: 'All categories', slug: '' }, ...packageCategories.value.map(c => ({ name: c, slug: c }))]
)
</script>

<template>
  <PageHeader title="Library" :count="`${modules.length} modules`">
    <template #actions>
      <button
        v-if="tab === 'modules'"
        class="btn-primary flex items-center gap-1.5"
        @click="showNewModule = !showNewModule"
      >
        <div class="i-carbon-add text-base"></div>
        {{ showNewModule ? 'Cancel' : 'New Module' }}
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">Loading library...</div>

    <template v-else>
      <!-- Tabs -->
      <div class="flex gap-4 mb-6 border-b border-gray-200">
        <button
          class="pb-2 text-sm font-medium border-b-2 transition-colors bg-transparent cursor-pointer"
          :class="tab === 'modules' ? 'border-indigo-500 text-indigo-600' : 'border-transparent text-gray-500 hover:text-gray-700'"
          @click="tab = 'modules'"
        >My Modules</button>
        <button
          class="pb-2 text-sm font-medium border-b-2 transition-colors bg-transparent cursor-pointer"
          :class="tab === 'browse' ? 'border-indigo-500 text-indigo-600' : 'border-transparent text-gray-500 hover:text-gray-700'"
          @click="tab = 'browse'"
        >Browse &amp; Install</button>
      </div>

      <!-- ===== MY MODULES TAB ===== -->
      <div v-if="tab === 'modules'" class="max-w-3xl">
        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

        <!-- Stats -->
        <div class="grid grid-cols-2 gap-4 mb-6">
          <SectionCard>
            <div class="text-sm text-gray-500 mb-1">Modules</div>
            <div class="text-2xl font-semibold text-gray-900">{{ modules.length }}</div>
          </SectionCard>
          <SectionCard>
            <div class="text-sm text-gray-500 mb-1">Total Exports</div>
            <div class="text-2xl font-semibold text-indigo-600">{{ totalExports }}</div>
          </SectionCard>
        </div>

        <!-- New module form -->
        <div v-if="showNewModule" class="mb-4 p-3 bg-gray-50 rounded-md">
          <div class="flex items-end gap-3">
            <div class="flex-1">
              <label class="block text-xs text-gray-500 mb-0.5">Module name</label>
              <input
                v-model="newModuleName"
                type="text"
                placeholder="e.g. callout"
                class="input-base"
                @keydown.enter="handleCreate"
              >
            </div>
            <button
              class="btn-primary"
              :disabled="!newModuleName.trim() || creating"
              @click="handleCreate"
            >
              Create
            </button>
          </div>
        </div>

        <!-- Module list -->
        <SectionCard>
          <div v-if="modules.length === 0" class="text-sm text-gray-400 py-4 text-center">
            No library modules yet. Create one to share reusable Typst functions across posts.
          </div>
          <div v-else class="divide-y divide-gray-100">
            <div
              v-for="m in modules"
              :key="m.name"
              class="py-3 flex items-center gap-3"
              :data-module="m.name"
            >
              <div class="w-8 h-8 rounded-md bg-indigo-50 flex items-center justify-center shrink-0">
                <div class="i-carbon-code text-sm text-indigo-500"></div>
              </div>

              <router-link
                :to="`/library/${m.name}`"
                class="flex-1 min-w-0 cursor-pointer hover:text-indigo-600 transition-colors"
              >
                <div class="text-sm font-medium text-gray-900">{{ m.filename }}</div>
                <div v-if="m.exports.length > 0" class="flex flex-wrap gap-1 mt-1">
                  <span
                    v-for="exp in m.exports.slice(0, 5)"
                    :key="exp"
                    class="text-[10px] px-1.5 py-0.5 rounded bg-gray-100 text-gray-500 font-mono"
                  >{{ exp }}</span>
                  <span
                    v-if="m.exports.length > 5"
                    class="text-[10px] px-1.5 py-0.5 rounded bg-gray-100 text-gray-400"
                  >+{{ m.exports.length - 5 }} more</span>
                </div>
                <div v-else class="text-xs text-gray-400 mt-0.5">No exports</div>
              </router-link>

              <span class="text-[10px] px-1.5 py-0.5 rounded-full bg-indigo-50 text-indigo-600 font-medium shrink-0">
                {{ m.exports.length }} {{ m.exports.length === 1 ? 'export' : 'exports' }}
              </span>

              <button
                class="text-gray-400 hover:text-red-500 bg-transparent border-none cursor-pointer disabled:opacity-30 disabled:cursor-not-allowed transition-colors"
                :disabled="deleting === m.name"
                title="Delete module"
                @click.stop="handleDelete(m.name)"
              >
                <div class="i-carbon-trash-can text-sm"></div>
              </button>
            </div>
          </div>
        </SectionCard>

        <!-- Usage hint -->
        <SectionCard class="mt-4">
          <div class="flex items-start gap-2.5">
            <div class="i-carbon-information text-sm text-indigo-400 shrink-0 mt-0.5"></div>
            <div>
              <div class="text-xs text-gray-500 mb-1">Import in posts:</div>
              <code class="text-xs bg-gray-50 px-2 py-1 rounded font-mono text-gray-700">
                #import "module.typ": function-name
              </code>
            </div>
          </div>
        </SectionCard>
      </div>

      <!-- ===== BROWSE & INSTALL TAB ===== -->
      <div v-if="tab === 'browse'">
        <ErrorBanner v-if="browseError" :message="browseError" @dismiss="browseError = ''" />

        <div v-if="browseLoading && !browseLoaded" class="text-sm text-gray-400 py-12 text-center flex flex-col items-center gap-2">
          <div class="i-carbon-renew text-xl text-gray-300 animate-spin"></div>
          Loading packages...
        </div>

        <template v-if="browseLoaded">
          <!-- Recommended for Blogs -->
          <section class="mb-8">
            <div class="flex items-center gap-2 mb-4">
              <div class="i-carbon-star-filled text-base text-amber-500"></div>
              <h2 class="text-sm font-semibold text-gray-900">Recommended for Blogs</h2>
              <span class="text-xs text-gray-400">{{ bundles.length }} curated packages</span>
            </div>
            <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3">
              <BundleCard
                v-for="b in bundles"
                :key="b.slug"
                :bundle="{ ...b, installed: b.installed || installedNames.has(b.slug) }"
                :installing="installingSlug === b.slug"
                @install="installBundle"
                @freeze="handleFreeze"
              />
            </div>
          </section>

          <!-- Typst Universe -->
          <section>
            <div class="flex items-center gap-2 mb-4">
              <div class="i-carbon-earth text-base text-indigo-500"></div>
              <h2 class="text-sm font-semibold text-gray-900">Typst Universe</h2>
              <span class="text-xs text-gray-400">{{ packageTotal.toLocaleString() }} packages</span>
            </div>

            <!-- Search + Filter -->
            <div class="flex items-center gap-3 mb-4">
              <div class="relative flex-1 max-w-xs">
                <div class="i-carbon-search absolute left-2.5 top-1/2 -translate-y-1/2 text-gray-400 text-sm pointer-events-none"></div>
                <input
                  v-model="searchQuery"
                  type="text"
                  placeholder="Search packages..."
                  class="input-base pl-8 w-full"
                >
              </div>
              <SearchSelect
                :model-value="categoryFilter"
                :options="categoryOptions"
                placeholder="All categories"
                @update:model-value="categoryFilter = $event as string"
              />
              <span v-if="browseLoading" class="text-xs text-gray-400 flex items-center gap-1">
                <div class="i-carbon-renew text-xs animate-spin"></div>
                Loading...
              </span>
            </div>

            <!-- Results -->
            <div v-if="packages.length === 0 && !browseLoading" class="py-12 text-center">
              <div class="i-carbon-search text-3xl text-gray-300 mx-auto mb-3"></div>
              <div class="text-sm text-gray-400">No packages match your search.</div>
              <div class="text-xs text-gray-300 mt-1">Try a different keyword or category.</div>
            </div>
            <div v-else class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3">
              <PackageCard
                v-for="p in packages"
                :key="p.name"
                :pkg="{ ...p, installed: p.installed || installedNames.has(p.name) }"
                :installing="installingSlug === p.name"
                @install="installPackage"
              />
            </div>

            <!-- Pagination -->
            <div v-if="totalPages > 1" class="flex items-center justify-center gap-2 mt-8">
              <button
                class="btn-secondary text-xs px-2.5 py-1 flex items-center gap-1"
                :disabled="packagePage <= 1"
                @click="prevPage"
              >
                <div class="i-carbon-chevron-left text-xs"></div>
                Previous
              </button>
              <span class="text-xs text-gray-500 px-3">
                Page {{ packagePage }} of {{ totalPages }}
              </span>
              <button
                class="btn-secondary text-xs px-2.5 py-1 flex items-center gap-1"
                :disabled="packagePage >= totalPages"
                @click="nextPage"
              >
                Next
                <div class="i-carbon-chevron-right text-xs"></div>
              </button>
            </div>
          </section>
        </template>
      </div>
    </template>
  </div>
</template>
