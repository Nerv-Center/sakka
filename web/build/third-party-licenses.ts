/**
 * Writes third-party-licenses.txt into the build output: the licence text of
 * every npm package that has a module in the output chunks (the main build
 * and the worker builds), and every `/*!` comment of the project's own
 * bundled source (ported code keeps its notice there). The production build
 * removes licence comments, so without this file no notice of bundled code
 * reaches web/dist. It does not cover files copied into the output without
 * passing through Rollup, and it skips the project's own packages that
 * web/package.json takes from a directory. A module of a package whose
 * package.json cannot be read fails the build instead of being left out.
 */
import { readdirSync, readFileSync, realpathSync, statSync } from 'node:fs'
import { join, relative, resolve } from 'node:path'
import type { Plugin } from 'vite'

const HEADER = 'Third-party code included in the sakka web frontend, with its licences.'
const RULE = '='.repeat(64)
const NO_LICENCE_FILE = 'No licence file in the package.'
const NODE_MODULES = /[\\/]node_modules[\\/]/
const LICENCE_FILE = /^(licen[cs]e|copying)/i
/** Licence file names that stand alone when present, in order of preference. */
const PREFERRED = ['license', 'license.md', 'license.txt']
const DEPENDENCY_FIELDS = ['dependencies', 'devDependencies', 'optionalDependencies', 'peerDependencies'] as const
const SOURCE_NOTICE = /\/\*![\s\S]*?\*\//g
/** Files whose `/*!` comments are notices; wasm and assets imported as `?raw` or `?url` are not. */
const SOURCE_FILE = /\.(?:[cm]?js|tsx?|vue|css)$/

type Manifest = { name?: unknown, version?: unknown, license?: unknown, licenses?: unknown, [field: string]: unknown }

/** The package.json in the directory; throws when it is missing, unreadable or not JSON. A byte order mark is accepted. */
const readManifest = (dir: string): Manifest => JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8').replace(/^\uFEFF/, '')) as Manifest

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

const resolved = (path: string): string => {
  try {
    return realpathSync(path)
  } catch {
    return path
  }
}

/** The module id as a path: no `\0` prefix, no `?query`, symlinks resolved when the file exists. */
const modulePath = (id: string): string => resolved(id.replace(/^\0/, '').replace(/\?.*$/, ''))

/** Names of the packages web/package.json takes from a directory with a `file:` spec; these are the project's own. */
function ownPackages(webDir: string): Set<string> {
  const names = new Set<string>()
  let manifest: Manifest
  try {
    manifest = readManifest(webDir)
  } catch {
    return names
  }
  for (const field of DEPENDENCY_FIELDS) {
    const dependencies = manifest[field]
    if (typeof dependencies !== 'object' || dependencies === null) continue
    for (const [name, spec] of Object.entries(dependencies)) {
      if (typeof spec === 'string' && spec.startsWith('file:') && isDirectory(resolve(webDir, spec.slice('file:'.length)))) names.add(name)
    }
  }
  return names
}

/** The package a path under node_modules belongs to: the directory after the last node_modules segment (two for a scope), and its name. */
function packageOf(path: string): { root: string, name: string } | undefined {
  const segments = path.split(/[\\/]/)
  const last = segments.lastIndexOf('node_modules')
  const first = segments[last + 1]
  const count = first?.startsWith('@') ? 2 : 1
  if (first === undefined || segments.length < last + 2 + count) return undefined
  return { root: segments.slice(0, last + 1 + count).join('/'), name: segments.slice(last + 1, last + 1 + count).join('/') }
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

const byText = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0)
const fileText = (path: string): string => readFileSync(path, 'utf8').replace(/\r\n?/g, '\n').trim()

/** The package's licence text: its LICENSE file when it has one, else every licence-named file; or the line saying it has none. */
function licenceText(root: string): string {
  const names = readdirSync(root).filter(name => LICENCE_FILE.test(name) && isFile(join(root, name))).sort(byText)
  const exact = PREFERRED.map(preferred => names.find(name => name.toLowerCase() === preferred)).find(name => name !== undefined)
  const chosen = exact === undefined ? names : [exact]
  return chosen.length === 0 ? NO_LICENCE_FILE : chosen.map(name => fileText(join(root, name))).join('\n\n')
}

/** The comment without its `/*!` and `*` markers, and without the ` * ` that starts each line when every line has one. */
function noticeText(comment: string): string {
  const [first, ...rest] = comment.slice('/*!'.length, -'*/'.length).replace(/\r\n?/g, '\n').split('\n')
  const decorated = rest.filter(line => line.trim() !== '').every(line => /^\s*\*/.test(line))
  return [first, ...rest.map(line => (decorated ? line.replace(/^\s*\* ?/, '') : line))].map(line => line.trimEnd()).join('\n').trim()
}

/**
 * The notices file for these module ids: an entry per npm package, sorted by
 * name, then an entry per own source file with a `/*!` comment, sorted by path.
 * The text does not depend on the order of the ids, the date or the checkout path.
 * Throws, naming the module id, when a module of a package has no readable package.json for that package.
 */
export function thirdPartyNotices(moduleIds: Iterable<string>, webDir: string): string {
  const realWebDir = resolved(webDir)
  const own = ownPackages(realWebDir)
  const manifests = new Map<string, Manifest>()
  const packages = new Map<string, string>()
  const sources = new Set<string>()
  for (const id of moduleIds) {
    const path = modulePath(id)
    if (NODE_MODULES.test(path)) {
      const found = packageOf(path)
      if (found === undefined) throw new Error(`third-party-licenses: module ${id} is in node_modules but not in a package.`)
      if (own.has(found.name)) continue
      let manifest = manifests.get(found.root)
      if (manifest === undefined) {
        try {
          manifest = readManifest(found.root)
        } catch (cause) {
          throw new Error(`third-party-licenses: cannot read ${found.root}/package.json for module ${id}.`, { cause })
        }
        if (manifest.name !== found.name) throw new Error(`third-party-licenses: ${found.root}/package.json names "${String(manifest.name)}", not "${found.name}", for module ${id}.`)
        manifests.set(found.root, manifest)
      }
      const key = `${found.name} ${typeof manifest.version === 'string' ? manifest.version : 'unknown version'}`
      if (!packages.has(key)) packages.set(key, `${key}\nLicense: ${licenceField(manifest)}\n\n${licenceText(found.root)}`)
    } else if (SOURCE_FILE.test(path) && isFile(path)) {
      sources.add(path)
    }
  }
  const notices = new Map<string, string>()
  for (const file of sources) {
    const comments = (readFileSync(file, 'utf8').match(SOURCE_NOTICE) ?? []).map(noticeText).filter(text => text !== '')
    if (comments.length > 0) notices.set(relative(realWebDir, file).split('\\').join('/'), comments.join('\n\n'))
  }
  const entries = [
    ...[...packages].sort(([a], [b]) => byText(a, b)).map(([, entry]) => entry),
    ...[...notices].sort(([a], [b]) => byText(a, b)).map(([path, text]) => `${path}\n\n${text}`),
  ]
  return [HEADER, ...entries.map(entry => `${RULE}\n${entry}`)].join('\n\n') + '\n'
}

const chunkModules = (bundle: Record<string, { type: string, modules?: object }>): string[] =>
  Object.values(bundle).flatMap(output => (output.type === 'chunk' && output.modules !== undefined ? Object.keys(output.modules) : []))

/**
 * The plugin that emits third-party-licenses.txt at the root of the build
 * output, and the worker plugins to register as `worker.plugins`. Vite bundles
 * a worker in its own Rollup build while the main build transforms the module
 * that imports it, which finishes before the main build's generateBundle, so
 * the worker plugins have recorded their modules by then.
 */
export function thirdPartyLicenses(webDir: string): { plugin: Plugin, workerPlugins: () => Plugin[] } {
  const ids = new Set<string>()
  return {
    plugin: {
      name: 'third-party-licenses',
      apply: 'build',
      generateBundle(_, bundle) {
        for (const id of chunkModules(bundle)) ids.add(id)
        this.emitFile({ type: 'asset', fileName: 'third-party-licenses.txt', source: thirdPartyNotices(ids, webDir) })
      },
    },
    workerPlugins: () => [{
      name: 'third-party-licenses-worker',
      generateBundle(_, bundle) {
        for (const id of chunkModules(bundle)) ids.add(id)
      },
    }],
  }
}
