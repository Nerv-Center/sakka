<script setup lang="ts">
import { ref, computed } from 'vue'
import { getSettings, updateSettings, triggerBuild } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'
import PageHeader from '@/components/ui/PageHeader.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import FormField from '@/components/ui/FormField.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'

interface ContactEntry {
  label: string
  url: string
  icon: string
}

const CONTACT_ICONS = [
  { value: '', label: 'No icon', icon: '' },
  { value: 'github', label: 'GitHub', icon: 'i-carbon-logo-github' },
  { value: 'email', label: 'Email', icon: 'i-carbon-email' },
  { value: 'twitter', label: 'X / Twitter', icon: 'i-carbon-logo-twitter' },
  { value: 'mastodon', label: 'Mastodon', icon: 'i-carbon-user-avatar-filled' },
  { value: 'discord', label: 'Discord', icon: 'i-carbon-logo-discord' },
  { value: 'matrix', label: 'Matrix', icon: 'i-carbon-chat' },
  { value: 'website', label: 'Website', icon: 'i-carbon-earth' },
  { value: 'rss', label: 'RSS', icon: 'i-carbon-rss' },
]

function iconClass(value: string): string {
  return CONTACT_ICONS.find(i => i.value === value)?.icon || ''
}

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
  if (links.value.length === 0) addLink()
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
  <PageHeader title="Contacts">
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
      <div class="max-w-xl space-y-5">
        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

        <SectionCard title="Page Settings">
          <div class="space-y-4">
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

            <div class="flex items-center justify-between py-1">
              <div>
                <div class="text-sm text-gray-900">Show in site navigation</div>
                <p class="text-xs text-gray-400 mt-0.5">Add a link to this page in the site header nav bar.</p>
              </div>
              <ToggleSwitch v-model="showInNav" />
            </div>
          </div>
        </SectionCard>

        <SectionCard title="Contact Links">
          <div class="space-y-2">
            <div
              v-for="(link, i) in links"
              :key="i"
              class="rounded-lg border border-gray-150 bg-gray-50/50 p-3"
            >
              <div class="flex items-center gap-3">
                <!-- Icon preview + selector -->
                <div class="flex items-center gap-2 shrink-0">
                  <div
                    v-if="link.icon"
                    :class="iconClass(link.icon)"
                    class="w-5 h-5 text-gray-500"
                  ></div>
                  <div v-else class="w-5 h-5 rounded bg-gray-200"></div>
                  <select
                    v-model="link.icon"
                    class="text-xs border border-gray-200 rounded px-1.5 py-1 bg-white w-24"
                  >
                    <option v-for="ic in CONTACT_ICONS" :key="ic.value" :value="ic.value">
                      {{ ic.label }}
                    </option>
                  </select>
                </div>

                <!-- Label -->
                <input
                  v-model="link.label"
                  type="text"
                  class="input-base flex-1"
                  placeholder="Label (e.g. GitHub, Email)"
                >

                <!-- Row actions -->
                <div class="flex items-center gap-0.5 shrink-0">
                  <button
                    class="w-6 h-6 flex items-center justify-center rounded text-gray-400 hover:text-gray-600 hover:bg-gray-100 border-none bg-transparent cursor-pointer"
                    :disabled="i === 0"
                    :class="{ 'opacity-30 cursor-default': i === 0 }"
                    title="Move up"
                    @click="moveLink(i, -1)"
                  >
                    <div class="i-carbon-chevron-up text-xs" />
                  </button>
                  <button
                    class="w-6 h-6 flex items-center justify-center rounded text-gray-400 hover:text-gray-600 hover:bg-gray-100 border-none bg-transparent cursor-pointer"
                    :disabled="i === links.length - 1"
                    :class="{ 'opacity-30 cursor-default': i === links.length - 1 }"
                    title="Move down"
                    @click="moveLink(i, 1)"
                  >
                    <div class="i-carbon-chevron-down text-xs" />
                  </button>
                  <button
                    class="w-6 h-6 flex items-center justify-center rounded text-gray-400 hover:text-red-500 hover:bg-red-50 border-none bg-transparent cursor-pointer"
                    title="Remove"
                    @click="removeLink(i)"
                  >
                    <div class="i-carbon-close text-xs" />
                  </button>
                </div>
              </div>

              <!-- URL on second line -->
              <div class="mt-2 pl-10">
                <input
                  v-model="link.url"
                  type="text"
                  class="input-base font-mono text-xs w-full"
                  placeholder="https://..."
                >
              </div>
            </div>
          </div>

          <button
            class="mt-3 px-3 py-1.5 text-xs rounded-md border border-dashed border-gray-300 text-gray-500 hover:border-indigo-400 hover:text-indigo-500 hover:bg-indigo-50/50 transition-colors bg-transparent cursor-pointer w-full"
            @click="addLink"
          >
            + Add link
          </button>

          <p class="mt-3 text-[10px] text-gray-400">
            Only links with both a label and URL are included. Empty entries are ignored.
          </p>
        </SectionCard>
      </div>
    </template>
  </div>
</template>
