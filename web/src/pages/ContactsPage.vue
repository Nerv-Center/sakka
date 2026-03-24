<script setup lang="ts">
import { ref, computed } from 'vue'
import { getSettings, updateSettings, triggerBuild } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'
import PageHeader from '@/components/ui/PageHeader.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import FormField from '@/components/ui/FormField.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'

interface ContactEntry {
  label: string
  url: string
  icon: string
}

const CONTACT_ICONS = [
  { value: '', label: 'None' },
  { value: 'github', label: 'GitHub' },
  { value: 'email', label: 'Email' },
  { value: 'twitter', label: 'X / Twitter' },
  { value: 'mastodon', label: 'Mastodon' },
  { value: 'discord', label: 'Discord' },
  { value: 'matrix', label: 'Matrix' },
  { value: 'website', label: 'Website' },
  { value: 'rss', label: 'RSS' },
]

const pageTitle = ref('Contact')
const pageBio = ref('')
const pagePath = ref('contact')
const showInNav = ref(false)
const links = ref<ContactEntry[]>([])

const error = ref('')
const saving = ref(false)
const saved = ref(false)

async function loadSettings() {
  const settings = await getSettings()
  const rt = settings.runtime_settings
  pageTitle.value = rt['contacts.title'] || 'Contact'
  pageBio.value = rt['contacts.bio'] || ''
  pagePath.value = rt['contacts.path'] || 'contact'
  showInNav.value = rt['contacts.in_nav'] === 'true'
  try {
    const parsed = JSON.parse(rt['contacts.links'] || '[]')
    links.value = parsed.length ? parsed : [{ label: '', url: '', icon: '' }]
  } catch {
    links.value = [{ label: '', url: '', icon: '' }]
  }
}

const { loading } = usePageLoad(loadSettings, error)

function addLink() {
  links.value.push({ label: '', url: '', icon: '' })
}

function removeLink(i: number) {
  links.value.splice(i, 1)
}

function moveLink(i: number, dir: -1 | 1) {
  const j = i + dir
  if (j < 0 || j >= links.value.length) return
  const tmp = links.value[i]
  links.value[i] = links.value[j]
  links.value[j] = tmp
}

const validLinks = computed(() =>
  links.value.filter(l => l.label.trim() && l.url.trim())
)

const previewUrl = computed(() => `/${pagePath.value.trim() || 'contact'}`)

async function save() {
  saving.value = true
  saved.value = false
  error.value = ''
  try {
    await updateSettings({
      contacts_title: pageTitle.value,
      contacts_bio: pageBio.value,
      contacts_path: pagePath.value.trim() || 'contact',
      contacts_links: JSON.stringify(validLinks.value),
      contacts_in_nav: showInNav.value,
    })
    await triggerBuild()
    saved.value = true
    setTimeout(() => { saved.value = false }, 2000)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to save')
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <PageHeader title="Contacts" subtitle="A contact page with your email, social links, and other ways to reach you.">
    <template #actions>
      <a
        :href="previewUrl"
        target="_blank"
        class="btn-secondary text-xs inline-flex items-center gap-1.5"
      >
        <div class="i-carbon-launch text-sm" />
        Preview
      </a>
      <button
        class="btn-primary text-xs"
        :disabled="saving"
        @click="save"
      >
        {{ saving ? 'Saving...' : saved ? 'Saved' : 'Save & Build' }}
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" text="Loading contacts..." />

    <template v-else>
      <div class="max-w-xl">
        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

        <SectionCard title="Page Settings">
          <div class="space-y-3.5">
            <div class="flex gap-4">
              <div class="flex-1">
                <FormField label="Page Title" hint="Heading shown at the top of the contacts page">
                  <input v-model="pageTitle" type="text" class="input-base" placeholder="Contact">
                </FormField>
              </div>
              <div class="w-40">
                <FormField label="URL Path" hint="Page will be served at this path">
                  <div class="flex items-center">
                    <span class="text-xs text-gray-400 mr-1">/</span>
                    <input v-model="pagePath" type="text" class="input-base font-mono" placeholder="contact">
                  </div>
                </FormField>
              </div>
            </div>

            <FormField label="Bio" hint="Short description below the title (optional)">
              <input v-model="pageBio" type="text" class="input-base" placeholder="Developer, writer, coffee addict.">
            </FormField>

            <label class="flex items-center gap-3 cursor-pointer">
              <input
                v-model="showInNav"
                type="checkbox"
                class="w-4 h-4 rounded border-gray-300 text-indigo-500 focus:ring-indigo-400"
              >
              <div>
                <span class="text-sm text-gray-900">Show in site navigation</span>
                <p class="text-xs text-gray-400 mt-0.5">Add a link to this page in the site header nav bar.</p>
              </div>
            </label>
          </div>
        </SectionCard>

        <SectionCard title="Contact Links" class="mt-5">
          <div class="space-y-3">
            <div
              v-for="(link, i) in links"
              :key="i"
              class="flex items-start gap-2 group"
            >
              <div class="w-28 shrink-0">
                <select
                  v-model="link.icon"
                  class="input-base text-xs"
                >
                  <option v-for="ic in CONTACT_ICONS" :key="ic.value" :value="ic.value">
                    {{ ic.label }}
                  </option>
                </select>
              </div>
              <div class="flex-1 space-y-1.5">
                <input
                  v-model="link.label"
                  type="text"
                  class="input-base"
                  placeholder="Label (e.g. GitHub, Email, Matrix)"
                >
                <input
                  v-model="link.url"
                  type="text"
                  class="input-base font-mono text-xs"
                  placeholder="https://..."
                >
              </div>
              <div class="flex flex-col gap-0.5 pt-1 opacity-0 group-hover:opacity-100 transition-opacity">
                <button
                  class="w-6 h-6 flex items-center justify-center rounded text-gray-400 hover:text-gray-600 hover:bg-gray-100"
                  :disabled="i === 0"
                  @click="moveLink(i, -1)"
                  title="Move up"
                >
                  <div class="i-carbon-chevron-up text-sm" />
                </button>
                <button
                  class="w-6 h-6 flex items-center justify-center rounded text-gray-400 hover:text-gray-600 hover:bg-gray-100"
                  :disabled="i === links.length - 1"
                  @click="moveLink(i, 1)"
                  title="Move down"
                >
                  <div class="i-carbon-chevron-down text-sm" />
                </button>
                <button
                  class="w-6 h-6 flex items-center justify-center rounded text-gray-400 hover:text-red-500 hover:bg-red-50"
                  @click="removeLink(i)"
                  title="Remove"
                >
                  <div class="i-carbon-close text-sm" />
                </button>
              </div>
            </div>
          </div>

          <button
            class="mt-3 text-xs text-indigo-500 hover:text-indigo-600"
            @click="addLink"
          >
            + Add link
          </button>
        </SectionCard>

        <p class="mt-4 text-[10px] text-gray-400">
          Only links with both a label and URL are included. Empty entries are ignored.
        </p>
      </div>
    </template>
  </div>
</template>
