<script setup lang="ts">
import { ref } from 'vue'
import { useSettingAnchor } from '@/settings/useSettingAnchor'
const root = ref<HTMLElement | null>(null)
useSettingAnchor(root)
/**
 * Space Settings tab. For a space-admin (or instance admin), renders the
 * access and inherited publishing defaults for this
 * space. A non-manager sees a read-only note.
 *
 * Instance admins also see a cross-link to the global-admin space console for
 * infra and lifecycle operations (space_type, git remote, deletion). Plain
 * space-admins do not have that route and must not see the link.
 */
import { useI18n } from 'vue-i18n'
import { useAuth } from '@/composables/useAuth'
import SettingsSurface from '@/kanri/settings/SettingsSurface.vue'
import PageHeader from '@/components/ui/PageHeader.vue'
import type { SpaceInfo } from '@/api/types'

const props = defineProps<{ space: SpaceInfo; canManage: boolean }>()
const { t } = useI18n()
const { isAdmin } = useAuth()
</script>

<template>
  <div ref="root">
    <PageHeader :title="t('kanri.shell.nav.views.accessPublishing')" />
    <div class="p-4 md:p-8">
      <template v-if="canManage">
        <SettingsSurface :scope="props.space" area="settings" />
        <!-- System-admin only: cross-link to the infra/lifecycle console. -->
        <!-- A space-admin who is not a system admin has no business on that route. -->
        <div v-if="isAdmin" class="console-link-wrap">
          <RouterLink
            :to="`/admin/spaces/${props.space.slug}`"
            class="console-link"
            data-testid="space-console-link"
          >
            <span class="i-carbon-launch link-ico"></span>
            {{ t('kanri.panels.settingsPanel.consoleLink') }}
          </RouterLink>
        </div>
      </template>

      <p v-else class="text-sm text-admin-muted" data-testid="kanri-settings-readonly">
        {{ t('kanri.panels.settingsPanel.readonlyNote') }}
      </p>
    </div>
  </div>
</template>

<style scoped>
.console-link-wrap {
  padding-top: 12px;
}
.console-link {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
  color: var(--admin-muted);
  text-decoration: none;
  border: 1px solid var(--admin-border, #ddd);
  border-radius: 6px;
  padding: 7px 12px;
  transition: color 0.15s, border-color 0.15s;
}
.console-link:hover {
  color: var(--admin-accent);
  border-color: var(--admin-accent);
}
.link-ico {
  display: inline-block;
  width: 14px;
  height: 14px;
  flex-shrink: 0;
}
</style>
