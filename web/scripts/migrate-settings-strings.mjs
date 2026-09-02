// One-shot: move page-scoped settings label/hint strings onto
// settings.fields.<manifest key>.{label,description,options.*} and delete
// the old keys. Idempotent per section. Usage: node scripts/migrate-settings-strings.mjs general
import { readFileSync, writeFileSync } from 'node:fs'

const FILE = new URL('../src/i18n/locales/en.json', import.meta.url)
const section = process.argv[2]

// old path -> new path (both dot paths under `settings`)
const MAPPINGS = {
  general: {
    'generalSettings.identity.siteTitleLabel': 'fields.site.title.label',
    'generalSettings.identity.baseUrlLabel': 'fields.base_url.label',
    'generalSettings.identity.baseUrlHint': 'fields.base_url.description',
    'generalSettings.identity.descriptionLabel': 'fields.site.description.label',
    'generalSettings.identity.descriptionHint': 'fields.site.description.description',
    'generalSettings.language.siteLanguageLabel': 'fields.site.locale.label',
    'generalSettings.language.siteLanguageHint': 'fields.site.locale.description',
    'generalSettings.language.dateStyleLabel': 'fields.site.date_format.label',
    'generalSettings.language.dateStyleHint': 'fields.site.date_format.description',
    'generalSettings.registration.openLabel': 'fields.registration_open.label',
    'generalSettings.registration.openHint': 'fields.registration_open.description',
    'generalSettings.registration.defaultRoleLabel': 'fields.default_role.label',
    'generalSettings.registration.defaultRoleHint': 'fields.default_role.description',
    'generalSettings.registration.roleAuthor': 'fields.default_role.options.author',
    'generalSettings.registration.roleEditor': 'fields.default_role.options.editor',
    'generalSettings.registration.roleAdmin': 'fields.default_role.options.admin',
    'generalSettings.registration.inviteLifetimeLabel': 'fields.invite_ttl_hours.label',
    'generalSettings.registration.inviteLifetimeHint': 'fields.invite_ttl_hours.description',
  },
  media: {
    'mediaSettings.imageConversion.webpHint': 'fields.media.convert.webp.description',
    'mediaSettings.imageConversion.avifHint': 'fields.media.convert.avif.description',
    'mediaSettings.imageConversion.jxlHint': 'fields.media.convert.jxl.description',
    'mediaSettings.imageConversion.qualityLabel': 'fields.media.convert.quality.label',
    'mediaSettings.imageConversion.qualityHint': 'fields.media.convert.quality.description',
    'mediaSettings.videoProcessing.thumbnailsLabel': 'fields.media.convert.video_thumbnails.label',
    'mediaSettings.videoProcessing.thumbnailsHint': 'fields.media.convert.video_thumbnails.description',
    'mediaSettings.videoTranscoding.normalizeLabel': 'fields.media.convert.video.normalize.label',
    'mediaSettings.videoTranscoding.normalizeHint': 'fields.media.convert.video.normalize.description',
    'mediaSettings.videoTranscoding.optimizeLabel': 'fields.media.convert.video.optimize.label',
    'mediaSettings.videoTranscoding.optimizeHint': 'fields.media.convert.video.optimize.description',
    'mediaSettings.videoTranscoding.av1Label': 'fields.media.convert.video.av1.label',
    'mediaSettings.videoTranscoding.av1Hint': 'fields.media.convert.video.av1.description',
    'mediaSettings.videoTranscoding.crfLabel': 'fields.media.convert.video.crf.label',
    'mediaSettings.videoTranscoding.crfHint': 'fields.media.convert.video.crf.description',
    'mediaSettings.videoTranscoding.maxHeightLabel': 'fields.media.convert.video.max_height.label',
    'mediaSettings.videoTranscoding.maxHeightHint': 'fields.media.convert.video.max_height.description',
  },
  // content, branding, integrations, git, security, crawler, kanri: added by their tasks
}

// Labels that no old key carries: written verbatim when absent.
const NEW_STRINGS = {
  general: {
    'fields.site.title.description': 'Shown in the header when no logo is set.',
    'fields.site.locale.options.none': 'Auto (browser default)',
  },
  media: {
    'fields.media.convert.webp.label': 'WebP',
    'fields.media.convert.avif.label': 'AVIF',
    'fields.media.convert.jxl.label': 'JPEG XL',
  },
}

const mapping = MAPPINGS[section]
if (!mapping) { console.error(`unknown section '${section}'`); process.exit(1) }

const doc = JSON.parse(readFileSync(FILE, 'utf8'))
const root = doc.settings

function get(path) { return path.split('.').reduce((n, k) => (n == null ? undefined : n[k]), root) }
function set(path, value) {
  const parts = path.split('.'); let node = root
  for (const k of parts.slice(0, -1)) { if (typeof node[k] !== 'object' || node[k] === null) node[k] = {}; node = node[k] }
  node[parts[parts.length - 1]] = value
}
function del(path) {
  const parts = path.split('.'); let node = root
  for (const k of parts.slice(0, -1)) { node = node?.[k]; if (!node) return }
  delete node[parts[parts.length - 1]]
}

for (const [oldPath, newPath] of Object.entries(mapping)) {
  const v = get(oldPath)
  if (typeof v === 'string') { set(newPath, v); del(oldPath) }
  else if (get(newPath) === undefined) { console.warn(`migrate-settings-strings: '${oldPath}' not found and '${newPath}' absent`) }
}
for (const [path, v] of Object.entries(NEW_STRINGS[section] ?? {})) {
  if (get(path) === undefined) set(path, v)
}
writeFileSync(FILE, JSON.stringify(doc, null, 2) + '\n')
console.log(`migrated ${Object.keys(mapping).length} keys for '${section}'`)
