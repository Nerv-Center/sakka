<script setup lang="ts">
/**
 * The admin shell's navigation on phones: the scope, every view of the
 * current level's areas, and the account actions, in a modal dialog that
 * opens from the left. Presentational: it lists what it is given and reports
 * the choice; the shell decides what each choice does and unmounts it.
 */
import { computed, nextTick, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useModalDialog } from '@/composables/useModalDialog'
import { useSpacesListI18n } from '@/composables/useSpacesListI18n'
import listMessages from '@/i18n/locales/spaces-list.en.json'
import type { TabDef } from './useShellNav'

const props = defineProps<{
  scopeGlyph: string
  scopeName: string
  /** Space type shown under the scope name, as stored; empty for the instance and the account. */
  scopeKind?: string
  /** The areas to list, as the shell's tabs hold them. */
  domains: TabDef[]
  activeView: string
  themeIcon: string
  themeTitle: string
  showSettings: boolean
  menuLabel: string
}>()
const emit = defineEmits<{
  close: []
  navigate: [path: string]
  pickSpace: []
  cycleTheme: []
  settings: []
  profile: []
  signOut: []
}>()

const { t } = useI18n()
const { t: listText } = useSpacesListI18n()
// The label the Spaces table uses; a type it has no label for is shown as stored.
const kindLabel = computed(() => props.scopeKind && Object.hasOwn(listMessages.types, props.scopeKind) ? listText(`types.${props.scopeKind}`) : props.scopeKind)
const dialog = ref<HTMLDialogElement | null>(null)
const scope = ref<HTMLButtonElement | null>(null)
useModalDialog(dialog, () => emit('close'), () => ({ closeOnBackdrop: true, initialFocus: scope.value ?? undefined }))
// A long list opens with the current view on screen, as the rail showed it.
onMounted(async () => {
  await nextTick()
  dialog.value?.querySelector('[aria-current="page"]')?.scrollIntoView({ block: 'nearest' })
})
</script>

<template>
  <dialog ref="dialog" class="shell-menu" :aria-label="menuLabel" data-testid="kanri-menu">
    <button ref="scope" type="button" class="menu-scope" aria-haspopup="dialog" data-testid="kanri-menu-scope" @click="emit('pickSpace')">
      <span class="menu-glyph" aria-hidden="true">{{ scopeGlyph }}</span>
      <span class="menu-scope-text">
        <span class="menu-scope-name">{{ scopeName }}</span>
        <span v-if="kindLabel" class="menu-scope-kind">{{ kindLabel }}</span>
      </span>
      <span class="i-carbon-chevron-down" aria-hidden="true"></span>
    </button>

    <div class="menu-list">
      <section v-for="domain in domains" :key="domain.id" :data-testid="`kanri-menu-section-${domain.id}`">
        <h2 class="menu-heading">{{ t(domain.labelKey) }}</h2>
        <template v-for="group in domain.groups" :key="group.id">
          <button
            v-for="view in group.views" :key="view.id" type="button" class="menu-row" :class="{ on: activeView === view.id }"
            :data-testid="`kanri-menu-view-${view.id}`" :aria-current="activeView === view.id ? 'page' : undefined"
            @click="emit('navigate', view.path)"
          ><span :class="view.icon" aria-hidden="true"></span>{{ t(view.labelKey) }}</button>
        </template>
      </section>
    </div>

    <div class="menu-foot">
      <button type="button" class="menu-row" data-testid="kanri-menu-theme" @click="emit('cycleTheme')">
        <span :class="themeIcon" aria-hidden="true"></span>{{ themeTitle }}
      </button>
      <button v-if="showSettings" type="button" class="menu-row" data-testid="kanri-menu-settings" @click="emit('settings')">
        <span class="i-carbon-settings" aria-hidden="true"></span>{{ t('kanri.shell.hybridShell.railSettingsTitle') }}
      </button>
      <button type="button" class="menu-row" data-testid="kanri-menu-profile" @click="emit('profile')">
        <span class="i-carbon-user-avatar" aria-hidden="true"></span>{{ t('kanri.shell.hybridShell.accountProfile') }}
      </button>
      <button type="button" class="menu-row" data-testid="kanri-menu-signout" @click="emit('signOut')">
        <span class="i-carbon-logout" aria-hidden="true"></span>{{ t('kanri.shell.hybridShell.accountSignOut') }}
      </button>
    </div>
  </dialog>
</template>

<style scoped>
.shell-menu {
  position: fixed; inset: 0 auto 0 0; margin: 0; padding: 0;
  width: min(316px, 85vw); height: 100dvh; max-width: none; max-height: none;
  background: var(--admin-surface); color: var(--admin-fg);
  border: 0; border-right: 1px solid var(--admin-border);
  box-shadow: 0 0 40px rgb(0 0 0 / .25);
}
.shell-menu[open] { display: flex; flex-direction: column; }
.shell-menu::backdrop { background: rgb(13 17 27 / .45); }

.menu-scope {
  display: flex; align-items: center; gap: 10px; flex-shrink: 0;
  min-height: 44px; padding: 12px; width: 100%;
  background: transparent; border: 0; border-bottom: 1px solid var(--admin-border);
  color: inherit; font: inherit; text-align: left; cursor: pointer;
}
.menu-glyph {
  width: 36px; height: 36px; border-radius: 8px; flex-shrink: 0;
  display: flex; align-items: center; justify-content: center;
  background: var(--admin-accent-soft); border: 1px solid var(--admin-border);
  color: var(--admin-accent-text); font-weight: 600; font-size: 17px;
}
.menu-scope-text { flex: 1; min-width: 0; display: flex; flex-direction: column; }
.menu-scope-name { font-weight: 600; font-size: 15px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.menu-scope-kind { font-size: 12px; color: var(--admin-muted); }

.menu-list { flex: 1; min-height: 0; overflow-y: auto; padding-bottom: 8px; }
.menu-heading {
  margin: 0; padding: 10px 12px 2px; font-size: 10px; font-weight: 400;
  letter-spacing: .08em; text-transform: uppercase; color: var(--admin-muted);
}
.menu-row {
  display: flex; align-items: center; gap: 12px;
  width: calc(100% - 12px); min-height: 44px; margin: 0 6px; padding: 0 14px;
  border: 0; border-radius: 8px; background: transparent;
  color: var(--admin-fg); font: inherit; font-size: 14px; text-align: left; cursor: pointer;
}
.menu-row:hover { background: var(--admin-accent-soft); }
.menu-row.on { background: var(--admin-accent-soft); color: var(--admin-accent-text); font-weight: 600; }
.menu-foot { flex-shrink: 0; border-top: 1px solid var(--admin-border); padding: 6px 0; }
</style>
