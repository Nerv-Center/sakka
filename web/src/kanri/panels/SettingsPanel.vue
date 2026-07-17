<script setup lang="ts">
/**
 * Space Settings tab. For a space-admin (or instance admin), renders the
 * scope-aware SettingsSurface bound to this space (the cascade indicators +
 * identity rows) plus the members section. A non-manager sees a read-only note.
 *
 * Instance admins also see a cross-link to the global-admin space console for
 * infra and lifecycle operations (space_type, git remote, deletion). Plain
 * space-admins do not have that route and must not see the link.
 */
import { useI18n } from 'vue-i18n'
import { useAuth } from '@/composables/useAuth'
import SettingsSurface from '@/kanri/settings/SettingsSurface.vue'
import PresentationSection from '@/kanri/settings/PresentationSection.vue'
import SaveFooter from '@/components/ui/SaveFooter.vue'
import { provideSettingsSave } from '@/composables/useSettingsSave'
import type { SpaceInfo } from '@/api/types'

const props = defineProps<{ space: SpaceInfo; canManage: boolean }>()
const { t } = useI18n()
const { isAdmin } = useAuth()
const { isDirty, saving, saveStatus, save, discard } = provideSettingsSave()
</script>

<template>
  <div class="settings" :class="isDirty ? 'pb-24' : ''">
    <template v-if="canManage">
      <SettingsSurface :scope="props.space" />
      <PresentationSection :space="props.space" />
      <SaveFooter :dirty="isDirty" :saving="saving" :save-status="saveStatus" @save="save()" @discard="discard()" />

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

    <div v-else class="punt">
      <div class="crumb">{{ props.space.slug }} <span class="sep">/</span> {{ t('kanri.panels.settingsPanel.crumbSettings') }}</div>
      <h2 class="title">{{ t('kanri.panels.settingsPanel.spaceSettings') }}</h2>
      <p class="muted" data-testid="kanri-settings-readonly">
        {{ t('kanri.panels.settingsPanel.readonlyNote') }}
      </p>
    </div>
  </div>
</template>

<style scoped>
.settings { padding-bottom: 28px; }
.punt { padding: 28px; max-width: 720px; }
.crumb {
  font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 10px;
  letter-spacing: .12em; text-transform: uppercase; color: var(--admin-accent);
}
.crumb .sep { opacity: .4; margin: 0 5px; }
.title { font-size: 22px; font-weight: 600; letter-spacing: -0.01em; margin: 6px 0 18px; color: var(--admin-fg); }
.muted { color: var(--admin-muted); font-size: 14px; }

.console-link-wrap {
  padding: 12px 28px 0;
  max-width: 720px;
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
