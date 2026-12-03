/**
 * Writes third-party-licenses.txt into the build output: the licence text of
 * every npm package that has a module in the output chunks, and every
 * `/*!` comment of the project's own bundled source (ported code keeps its
 * notice there). The production build removes licence comments, so without
 * this file no notice of bundled code reaches web/dist. It does not cover
 * files copied into the output without passing through Rollup, and it skips
 * the project's own packages that web/package.json takes from a directory.
 */
import { readdirSync, readFileSync, realpathSync, statSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'
import type { Plugin } from 'vite'

const HEADER = 'Third-party code included in the sakka web frontend, with its licences.'
const RULE = '='.repeat(64)
const NO_LICENCE_FILE = 'No licence file in the package.'
const NODE_MODULES = /[\\/]node_modules[\\/]/
const LICENCE_FILE = /^(licen[cs]e|copying)/i
/** Licence file names in order of preference; any other name that starts like a licence file comes after these. */
const PREFERRED = ['license', 'license.md', 'license.txt']
const DEPENDENCY_FIELDS = ['dependencies', 'devDependencies', 'optionalDependencies', 'peerDependencies'] as const
const SOURCE_NOTICE = /\/\*![\s\S]*?\*\//g

type Manifest = { name?: unknown, version?: unknown, license?: unknown, licenses?: unknown, [field: string]: unknown }

const readManifest = (dir: string): Manifest | undefined => {
  try {
    return JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8')) as Manifest
  } catch {
    return undefined
  }
}

const isFile = (path: string): boolean => {
  try {
    return statSync(path).isFile()
  } catch {
    return false
  }
}

const isDirectory = (path: string): boolean => {
  try {
    return statSync(path).isDirectory()
  } catch {
    return false
  }
}

/** The module id as a path: no `\0` prefix, no `?query`, symlinks resolved when the file exists. */
function modulePath(id: string): string {
  const path = id.replace(/^\0/, '').replace(/\?.*$/, '')
  try {
    return realpathSync(path)
  } catch {
    return path
  }
}

/** Names of the packages web/package.json takes from a directory with a `file:` spec; these are the project's own. */
function ownPackages(webDir: string): Set<string> {
  const manifest = readManifest(webDir)
  const names = new Set<string>()
  for (const field of DEPENDENCY_FIELDS) {
    const dependencies = manifest?.[field]
    if (typeof dependencies !== 'object' || dependencies === null) continue
    for (const [name, spec] of Object.entries(dependencies)) {
      if (typeof spec === 'string' && spec.startsWith('file:') && isDirectory(resolve(webDir, spec.slice('file:'.length)))) names.add(name)
    }
  }
  return names
}

/** The nearest ancestor directory of the file whose package.json has a name; stub package.json files without one are passed over. */
function packageRoot(file: string): string | undefined {
  for (let dir = dirname(file); ; dir = dirname(dir)) {
    if (typeof readManifest(dir)?.name === 'string') return dir
    if (dirname(dir) === dir) return undefined
  }
}

function licenceField(manifest: Manifest): string {
  const { license, licenses } = manifest
  if (typeof license === 'string') return license
  if (typeof license === 'object' && license !== null && typeof (license as { type?: unknown }).type === 'string') return (license as { type: string }).type
  if (Array.isArray(licenses)) {
    const types = licenses.map(entry => (typeof entry === 'string' ? entry : (entry as { type?: unknown } | null)?.type)).filter((type): type is string => typeof type === 'string')
    if (types.length > 0) return types.join(' OR ')
  }
  return 'not stated'
}

/** The text of the package's licence file, or the line saying it has none. */
function licenceText(root: string): string {
  const names = readdirSync(root).filter(name => LICENCE_FILE.test(name) && isFile(join(root, name))).sort()
  const rank = (name: string): number => {
    const index = PREFERRED.indexOf(name.toLowerCase())
    return index === -1 ? PREFERRED.length : index
  }
  const [chosen] = names.sort((a, b) => rank(a) - rank(b))
  return chosen === undefined ? NO_LICENCE_FILE : readFileSync(join(root, chosen), 'utf8').replace(/\r\n?/g, '\n').trim()
}

/** The comment without its `/*!` and `*` markers and the ` * ` that starts each line. */
function noticeText(comment: string): string {
  return comment
    .slice('/*!'.length, -'*/'.length)
    .replace(/\r\n?/g, '\n')
    .split('\n')
    .map(line => line.replace(/^\s*\* ?/, '').trimEnd())
    .join('\n')
    .trim()
}

const byText = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0)

/**
 * The notices file for these module ids: an entry per npm package, sorted by
 * name, then an entry per own source file with a `/*!` comment, sorted by path.
 * The text does not depend on the order of the ids, the date or the checkout path.
 */
export function thirdPartyNotices(moduleIds: Iterable<string>, webDir: string): string {
  const own = ownPackages(webDir)
  const packages = new Map<string, string>()
  const sources = new Set<string>()
  for (const id of moduleIds) {
    const path = modulePath(id)
    if (NODE_MODULES.test(path)) {
      const root = packageRoot(path)
      const manifest = root === undefined ? undefined : readManifest(root)
      if (root === undefined || manifest === undefined) continue
      const name = String(manifest.name)
      if (own.has(name)) continue
      const key = `${name} ${typeof manifest.version === 'string' ? manifest.version : 'unknown version'}`
      if (packages.has(key)) continue
      packages.set(key, `${key}\nLicense: ${licenceField(manifest)}\n\n${licenceText(root)}`)
    } else if (isFile(path)) {
      sources.add(path)
    }
  }
  const entries = [...packages.keys()].sort(byText).map(key => packages.get(key)!)
  const ownSources = new Map<string, string>()
  for (const file of sources) {
    const comments = (readFileSync(file, 'utf8').match(SOURCE_NOTICE) ?? []).map(noticeText).filter(text => text !== '')
    if (comments.length > 0) ownSources.set(relative(webDir, file).split('\\').join('/'), comments.join('\n\n'))
  }
  for (const path of [...ownSources.keys()].sort(byText)) entries.push(`${path}\n\n${ownSources.get(path)!}`)
  return [HEADER, ...entries.map(entry => `${RULE}\n${entry}`)].join('\n\n') + '\n'
}

/** Emits third-party-licenses.txt at the root of the build output. */
export function thirdPartyLicenses(webDir: string): Plugin {
  return {
    name: 'third-party-licenses',
    apply: 'build',
    generateBundle(_, bundle) {
      const ids = Object.values(bundle).flatMap(output => (output.type === 'chunk' ? Object.keys(output.modules) : []))
      this.emitFile({ type: 'asset', fileName: 'third-party-licenses.txt', source: thirdPartyNotices(ids, webDir) })
    },
  }
}
