<script setup lang="ts">
import { ref, computed, watch, onBeforeUnmount } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  listLibModules, updateLibModule, deleteLibModule,
  listBundles, searchPackages, freezeBundle,
} from '@/api/client'
import type { LibModule, BundleInfo, PackageInfo } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import FilterBar from '@/components/ui/FilterBar.vue'
import BundleCard from '@/components/library/BundleCard.vue'
import PackageCard from '@/components/library/PackageCard.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import StatCard from '@/components/ui/StatCard.vue'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()

// --- State ---
const tab = ref<'modules' | 'browse'>('modules')
const modules = ref<LibModule[]>([])
const showNewModule = ref(false)
const newModuleName = ref('')
const creating = ref(false)
const deleting = ref('')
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
const { loading } = usePageLoad(async () => {
  modules.value = await listLibModules()
}, error)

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
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not create module. Try again.')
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
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not delete module. Try again.')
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
  } catch (e: unknown) {
    browseError.value = toErrorMessage(e, 'Could not load packages. Reload the page to try again.')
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

onBeforeUnmount(() => {
  if (searchTimer) clearTimeout(searchTimer)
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
  } catch (e: unknown) {
    browseError.value = toErrorMessage(e, 'Could not search packages. Reload the page to try again.')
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
  } catch (e: unknown) {
    browseError.value = toErrorMessage(e, 'Could not install bundle. Try again.')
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
  } catch (e: unknown) {
    browseError.value = toErrorMessage(e, 'Could not update freeze status. Try again.')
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
  } catch (e: unknown) {
    browseError.value = toErrorMessage(e, 'Could not install package. Try again.')
  } finally {
    installingSlug.value = ''
  }
}

// Switch to browse tab loads data lazily
watch(tab, (v) => {
  if (v === 'browse') loadBrowse()
})

const categoryOptions = computed(() =>
  [{ name: t('pages.libraryPage.allCategories'), slug: '' }, ...packageCategories.value.map(c => ({ name: c, slug: c }))]
)
</script>

<template>
  <PageHeader :title="t('pages.libraryPage.title')" :count="t('pages.libraryPage.moduleCount', { n: modules.length })">
    <template #actions>
      <button
        v-if="tab === 'modules'"
        class="btn-primary flex items-center gap-1.5"
        @click="showNewModule = !showNewModule"
      >
        <div class="i-carbon-add text-base"></div>
        {{ showNewModule ? t('pages.libraryPage.cancel') : t('pages.libraryPage.newModule') }}
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" :text="t('pages.libraryPage.loading')" />

    <template v-else>
      <!-- Tabs -->
      <div class="flex gap-4 mb-6 border-b border-admin-border">
        <button
          class="pb-2 text-sm font-medium border-none border-b-2 transition-colors bg-transparent cursor-pointer outline-none"
          :class="tab === 'modules' ? 'border-b-admin-accent text-admin-accent' : 'border-b-transparent text-admin-muted hover:text-admin-fg'"
          @click="tab = 'modules'"
        >{{ t('pages.libraryPage.tabModules') }}</button>
        <button
          class="pb-2 text-sm font-medium border-none border-b-2 transition-colors bg-transparent cursor-pointer outline-none"
          :class="tab === 'browse' ? 'border-b-admin-accent text-admin-accent' : 'border-b-transparent text-admin-muted hover:text-admin-fg'"
          @click="tab = 'browse'"
        >{{ t('pages.libraryPage.tabBrowse') }}</button>
      </div>

      <!-- ===== MY MODULES TAB ===== -->
      <div v-if="tab === 'modules'" data-testid="library-modules-tab">
        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

        <!-- Stats -->
        <!-- Same columns as the Home stat cards, so two cards do not stretch to half the page -->
        <div class="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-5 gap-3 sm:gap-4 mb-6" data-testid="library-stats">
          <StatCard :label="t('pages.libraryPage.statModules')" :value="modules.length" />
          <StatCard :label="t('pages.libraryPage.statExports')" :value="totalExports" value-class="text-admin-accent" />
        </div>

        <!-- New module form -->
        <div v-if="showNewModule" class="mb-4 p-3 bg-admin-surface rounded-md">
          <div class="flex items-end gap-3">
            <div class="flex-1">
              <label class="block text-xs text-admin-muted mb-0.5">{{ t('pages.libraryPage.newModuleLabel') }}</label>
              <input
                v-model="newModuleName"
                type="text"
                :placeholder="t('pages.libraryPage.newModulePlaceholder')"
                class="input-base"
                @keydown.enter="handleCreate"
              >
            </div>
            <button
              class="btn-primary"
              :disabled="!newModuleName.trim() || creating"
              @click="handleCreate"
            >
              {{ t('pages.libraryPage.create') }}
            </button>
          </div>
        </div>

        <!-- Module list -->
        <SectionCard>
          <EmptyState v-if="modules.length === 0" compact>
            {{ t('pages.libraryPage.empty') }}
          </EmptyState>
          <div v-else class="divide-y divide-admin-border">
            <div
              v-for="m in modules"
              :key="m.name"
              class="py-3 flex items-center gap-3"
              :data-module="m.name"
            >
              <div class="w-8 h-8 rounded-md bg-admin-accent-soft flex items-center justify-center shrink-0">
                <div class="i-carbon-code text-sm text-admin-accent"></div>
              </div>

              <router-link
                :to="`/library/${m.name}`"
                class="flex-1 min-w-0 cursor-pointer hover:text-admin-accent transition-colors"
              >
                <div class="text-sm font-medium text-admin-fg">{{ m.filename }}</div>
                <div v-if="m.exports.length > 0" class="flex flex-wrap gap-1 mt-1">
                  <span
                    v-for="exp in m.exports.slice(0, 5)"
                    :key="exp"
                    class="text-[10px] px-1.5 py-0.5 rounded bg-admin-surface text-admin-muted font-mono"
                  >{{ exp }}</span>
                  <span
                    v-if="m.exports.length > 5"
                    class="text-[10px] px-1.5 py-0.5 rounded bg-admin-surface text-admin-muted"
                  >+{{ m.exports.length - 5 }} more</span>
                </div>
                <div v-else class="text-xs text-admin-muted mt-0.5">{{ t('pages.libraryPage.noExports') }}</div>
              </router-link>

              <span class="text-[10px] px-1.5 py-0.5 rounded-full bg-admin-accent-soft text-admin-accent font-medium shrink-0">
                {{ t('pages.libraryPage.exportCount', { n: m.exports.length }) }}
              </span>

              <button
                class="text-admin-muted hover:text-red-500 bg-transparent border-none cursor-pointer disabled:opacity-30 disabled:cursor-not-allowed transition-colors"
                :disabled="deleting === m.name"
                :title="t('pages.libraryPage.deleteModule')"
                @click.stop="handleDelete(m.name)"
              >
                <div class="i-carbon-trash-can block text-sm"></div>
              </button>
            </div>
          </div>
        </SectionCard>

        <!-- Usage hint -->
        <SectionCard class="mt-4">
          <div class="flex items-start gap-2.5">
            <div class="i-carbon-information text-sm text-admin-accent shrink-0 mt-0.5"></div>
            <div>
              <div class="text-xs text-admin-muted mb-1">{{ t('pages.libraryPage.importHint') }}</div>
              <code class="text-xs bg-admin-surface px-2 py-1 rounded font-mono text-admin-fg">
                #import "module.typ": function-name
              </code>
            </div>
          </div>
        </SectionCard>
      </div>

      <!-- ===== BROWSE & INSTALL TAB ===== -->
      <div v-if="tab === 'browse'">
        <ErrorBanner v-if="browseError" :message="browseError" @dismiss="browseError = ''" />

        <LoadingPlaceholder v-if="browseLoading && !browseLoaded" :text="t('pages.libraryPage.loadingPackages')" spinner />

        <template v-if="browseLoaded">
          <!-- Recommended for Blogs -->
          <section class="mb-8">
            <div class="flex items-center gap-2 mb-4">
              <div class="i-carbon-star-filled text-base text-amber-500"></div>
              <h2 class="text-sm font-semibold text-admin-fg">{{ t('pages.libraryPage.recommendedTitle') }}</h2>
              <span class="text-xs text-admin-muted">{{ t('pages.libraryPage.curatedCount', { n: bundles.length }) }}</span>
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
              <div class="i-carbon-earth text-base text-admin-accent"></div>
              <h2 class="text-sm font-semibold text-admin-fg">{{ t('pages.libraryPage.universeTitle') }}</h2>
              <span class="text-xs text-admin-muted">{{ t('pages.libraryPage.packageCount', { n: packageTotal.toLocaleString() }, packageTotal) }}</span>
            </div>

            <!-- Search + Filter -->
            <FilterBar
              v-model:search="searchQuery"
              :placeholder="t('pages.libraryPage.searchPackages')"
              expandable="never"
              search-class="flex-1 max-w-xs"
              class="mb-4"
            >
              <template #filters>
                <SearchSelect
                  :model-value="categoryFilter"
                  :options="categoryOptions"
                  :placeholder="t('pages.libraryPage.allCategories')"
                  @update:model-value="categoryFilter = $event as string"
                />
              </template>
              <template #actions>
                <span v-if="browseLoading" class="text-xs text-admin-muted flex items-center gap-1">
                  <div class="i-carbon-renew text-xs animate-spin"></div>
                  {{ t('pages.libraryPage.loadingPackages') }}
                </span>
              </template>
            </FilterBar>

            <!-- Results -->
            <div v-if="packages.length === 0 && !browseLoading" class="py-12 text-center">
              <div class="i-carbon-search block text-3xl text-admin-muted mx-auto mb-3"></div>
              <div class="text-sm text-admin-muted">{{ t('pages.libraryPage.noPackages') }}</div>
              <div class="text-xs text-admin-muted mt-1">{{ t('pages.libraryPage.noPackagesHint') }}</div>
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
                {{ t('pages.libraryPage.previous') }}
              </button>
              <span class="text-xs text-admin-muted px-3">
                {{ t('pages.libraryPage.pageOf', { page: packagePage, total: totalPages }) }}
              </span>
              <button
                class="btn-secondary text-xs px-2.5 py-1 flex items-center gap-1"
                :disabled="packagePage >= totalPages"
                @click="nextPage"
              >
                {{ t('pages.libraryPage.next') }}
                <div class="i-carbon-chevron-right text-xs"></div>
              </button>
            </div>
          </section>
        </template>
      </div>
    </template>
  </div>
</template>
