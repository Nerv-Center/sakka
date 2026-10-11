<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { Value } from '@sinclair/typebox/value'
import { ThemeInfo } from '@/api/generated/theme_info.tb'

type PaletteColor = NonNullable<ThemeInfo['palette']>['paper']

const props = defineProps<{ theme: string; palette?: unknown }>()
const { t } = useI18n()
const colors = computed(() => {
  if (!Value.Check(ThemeInfo.properties.palette, props.palette) || props.palette == null) return null
  const p = props.palette
  if (Object.values(p).some(c => ![c.r, c.g, c.b].every(Number.isInteger))) return null
  const css = (c: PaletteColor) => `rgba(${c.r}, ${c.g}, ${c.b}, ${c.a})`
  return {
    '--sample-bg': css(p.paper), '--sample-fg': css(p.ink),
    '--sample-accent': css(p.accent), '--sample-muted': css(p.muted),
    '--sample-border': css(p.rule), '--sample-panel': css(p.panel),
  }
})
</script>

<template>
  <div class="theme-thumbnail" :data-state="colors ? 'ready' : 'unavailable'" :style="colors ?? undefined"
    role="img" :aria-label="t(colors ? 'pages.themesPage.previewTitle' : 'pages.themesPage.previewUnavailable', { theme })">
    <div v-if="colors" class="mini-page" aria-hidden="true">
      <div class="mini-nav"><b>{{ t('pages.themesPage.sampleSite') }}</b><span></span><span></span><i></i></div>
      <div class="mini-feature">
        <div class="mini-copy"><div class="eyebrow"></div><strong>{{ t('pages.themesPage.sampleHeading') }}</strong><div class="line"></div><div class="line short"></div><div class="mini-button"></div></div>
        <div class="mini-art"><span></span><span></span><span></span></div>
      </div>
      <div class="mini-cards"><div v-for="n in 3" :key="n"><b></b><span></span><span></span></div></div>
    </div>
    <span v-else class="preview-status">{{ t('pages.themesPage.previewUnavailable') }}</span>
  </div>
</template>

<style scoped>
.theme-thumbnail { box-sizing: border-box; width: 100%; height: 184px; padding: 18px 22px; overflow: hidden; background: var(--sample-bg, var(--admin-surface)); color: var(--sample-fg, var(--admin-text)); display: flex; align-items: center; justify-content: center; }
.mini-page { width: 100%; max-width: 320px; }
.mini-nav { display: flex; align-items: center; gap: 8px; padding-bottom: 10px; border-bottom: 1px solid var(--sample-border); }
.mini-nav b { font-size: 11px; line-height: 1; font-weight: 600; margin-right: auto; }
.mini-nav span { width: 15px; height: 2px; background: var(--sample-muted); }
.mini-nav i { width: 6px; height: 6px; border-radius: 50%; background: var(--sample-accent); margin-left: 4px; }
.mini-feature { display: grid; grid-template-columns: 1.6fr 1fr; gap: 16px; padding: 14px 0; align-items: center; }
.mini-copy { min-width: 0; }
.mini-copy strong { display: block; font-size: 17px; font-weight: 600; line-height: 1.2; letter-spacing: -.3px; }
.eyebrow { width: 20px; height: 3px; background: var(--sample-accent); margin-bottom: 7px; }
.line { height: 2px; background: var(--sample-muted); width: 92%; margin-top: 7px; opacity: .65; }
.line.short { width: 65%; margin-top: 4px; }
.mini-button { height: 10px; width: 35px; border-radius: 2px; background: var(--sample-accent); margin-top: 9px; }
.mini-art { height: 67px; position: relative; overflow: hidden; border: 1px solid var(--sample-border); border-radius: 4px; background: var(--sample-panel); }
.mini-art span { position: absolute; background: var(--sample-accent); width: 48%; height: 48%; }
.mini-art span:nth-child(1) { left: 14%; top: 16%; opacity: .22; }
.mini-art span:nth-child(2) { right: 12%; bottom: 14%; opacity: .55; }
.mini-art span:nth-child(3) { right: 12%; top: 16%; width: 15%; height: 16%; border-radius: 50%; }
.mini-cards { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 8px; }
.mini-cards > div { padding: 8px; background: var(--sample-panel); border: 1px solid var(--sample-border); border-radius: 3px; }
.mini-cards b, .mini-cards span { display: block; height: 2px; background: var(--sample-muted); margin-top: 4px; }
.mini-cards b { width: 65%; background: var(--sample-fg); margin: 0 0 6px; }
.mini-cards span:last-child { width: 70%; }
.preview-status { color: var(--admin-muted); font-size: .75rem; }
</style>
