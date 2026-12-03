/**
 * Writes third-party-licenses.txt into the build output: the licence text of
 * every npm package that has a module in the output chunks (the main build
 * and the worker builds), and every `/*!` comment of the project's own
 * bundled source (ported code keeps its notice there). The production build
 * removes licence comments, so without this file no notice of bundled code
 * reaches web/dist. Packages whose code reaches the output without passing
 * through Rollup, such as UnoCSS's icon sets, are listed when named to the
 * plugin. It does not cover other files copied into the output, nor the Rust
 * crates compiled into the WebAssembly modules, and it skips the project's
 * own packages that web/package.json takes from a directory. A module of a
 * package whose package.json cannot be read fails the build instead of being
 * left out.
 */
import { readdirSync, readFileSync, realpathSync, statSync } from 'node:fs'
import { isAbsolute, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import type { Plugin } from 'vite'

const HEADER = 'Licences of the npm packages and source files bundled in the sakka web frontend.'
/** Licence texts committed under web/build/licenses, by SPDX id, for packages that ship no licence file. */
const COMMITTED_LICENCES: Record<string, string> = { 'Apache-2.0': 'Apache-2.0.txt' }
const COMMITTED_LICENCES_DIR = fileURLToPath(new URL('./licenses/', import.meta.url))
const RULE = '='.repeat(64)
const NO_LICENCE_FILE = 'No licence file in the package.'
const NODE_MODULES = /[\\/]node_modules[\\/]/
const DOCUMENT_EXTENSION = /\.(?:md|txt|markdown|rst)$/i
/** The part of a licence file name after the word: separated parts of letters and digits (`-MIT`, `-2.0`, `.APACHE`). */
const LICENCE_SUFFIX = /^(?:[-._][a-z0-9]+)*$/i
const LICENCE_WORD = /^(?:licen[cs]e|copying)/i
const CODE_OR_DATA_EXTENSION = /\.(?:[cm]?[jt]sx?|map|json|css|html?|ya?ml|xml|wasm|py|rs|go|sh)$/i
const NOTICE_FILE = /^notice(?:\.(?:md|txt))?$/i
/** Licence file names that come first when present, in this order. */
const PREFERRED = ['license', 'license.md', 'license.txt']
const DEPENDENCY_FIELDS = ['dependencies', 'devDependencies', 'optionalDependencies', 'peerDependencies'] as const
const SOURCE_NOTICE = /\/\*![\s\S]*?\*\//g
/**
 * Files whose `/*!` comments are notices, judged by the extension after the
 * query is removed, so a stylesheet imported with `?raw` counts; wasm does not.
 */
const SOURCE_FILE = /\.(?:[cm]?js|tsx?|vue|css)$/

type Manifest = { name?: unknown, version?: unknown, license?: unknown, licenses?: unknown, [field: string]: unknown }

const isManifest = (value: unknown): value is Manifest => typeof value === 'object' && value !== null && !Array.isArray(value)

/** The package.json in the directory; throws when it is missing, unreadable, not JSON or not an object. A byte order mark is accepted. */
function readManifest(dir: string): Manifest {
  const manifest: unknown = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8').replace(/^\uFEFF/, ''))
  if (!isManifest(manifest)) throw new Error('package.json is not an object')
  return manifest
}

/** Whether the file name is a licence file: the word alone, or with separated letters and digits, then an optional document extension; never code or data. */
function isLicenceFile(name: string): boolean {
  const stem = name.replace(DOCUMENT_EXTENSION, '')
  const word = LICENCE_WORD.exec(stem)?.[0]
  if (word === undefined) return false
  const suffix = stem.slice(word.length)
  return LICENCE_SUFFIX.test(suffix) && !CODE_OR_DATA_EXTENSION.test(suffix)
}

/** What the path is, or undefined when it does not exist. */
const kindOf = (path: string): 'file' | 'directory' | undefined => {
  try {
    const stats = statSync(path)
    return stats.isFile() ? 'file' : stats.isDirectory() ? 'directory' : undefined
  } catch {
    return undefined
  }
}

const resolved = (path: string): string => {
  try {
    return realpathSync(path)
  } catch {
    return path
  }
}

/**
 * The module id as a path: one leading `\0` (the prefix of a plugin's proxy
 * for a real file) and the `?query` removed, symlinks resolved when the file
 * exists. Undefined when what is left is not an absolute path, as with
 * `\0vite/preload-helper.js` and `\0plugin-vue:export-helper`.
 */
function modulePath(id: string): string | undefined {
  const path = id.replace(/^\0/, '').replace(/\?.*$/, '')
  return isAbsolute(path) ? resolved(path) : undefined
}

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
      if (typeof spec === 'string' && spec.startsWith('file:') && kindOf(resolve(webDir, spec.slice('file:'.length))) === 'directory') names.add(name)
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

/**
 * A package.json value as one header line: each run of control characters
 * (newlines, form feeds, tabs) and line or paragraph separators becomes one
 * space, so a value cannot add lines that read as another entry.
 */
const oneLine = (value: string): string => value.replace(/[\p{Cc}\u2028\u2029]+/gu, ' ').trim()

/** Where the package's source is: its repository URL, or else its homepage; undefined when it names neither. */
function sourceField(manifest: Manifest): string | undefined {
  const { repository, homepage } = manifest
  if (typeof repository === 'string') return repository
  const url = typeof repository === 'object' && repository !== null ? (repository as { url?: unknown }).url : undefined
  if (typeof url === 'string') return url
  return typeof homepage === 'string' ? homepage : undefined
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

const preferenceOf = (name: string): number => {
  const index = PREFERRED.indexOf(name.toLowerCase())
  return index === -1 ? PREFERRED.length : index
}

/**
 * The text to ship for a package: every licence file (LICENSE, LICENSE.md and
 * LICENSE.txt first, the rest sorted); without one, the committed text of the
 * licence its manifest names, or else the line saying it has none; then its
 * NOTICE file text under a `NOTICE:` line when it has one. A text that several
 * files share is written once.
 */
function licenceAndNoticeText(root: string, licence: string): string {
  const names = readdirSync(root)
  const read = (wanted: string[]): string[] => [...new Set(wanted.filter(name => kindOf(join(root, name)) === 'file').map(name => fileText(join(root, name))))]
  const licences = read(names.filter(isLicenceFile).sort((a, b) => preferenceOf(a) - preferenceOf(b) || byText(a, b)))
  const notices = read(names.filter(name => NOTICE_FILE.test(name)).sort(byText))
  const committed = Object.hasOwn(COMMITTED_LICENCES, licence) ? fileText(join(COMMITTED_LICENCES_DIR, COMMITTED_LICENCES[licence])) : NO_LICENCE_FILE
  return [
    ...(licences.length === 0 ? [committed] : licences),
    ...(notices.length === 0 ? [] : [`NOTICE:\n${notices.join('\n\n')}`]),
  ].join('\n\n')
}

/** The comment without its `/*!` and `*` markers, and without the ` * ` that starts each line when every line has one. */
function noticeText(comment: string): string {
  const [first, ...rest] = comment.slice('/*!'.length, -'*/'.length).replace(/\r\n?/g, '\n').split('\n')
  const decorated = rest.filter(line => line.trim() !== '').every(line => /^\s*\*/.test(line))
  return [first, ...rest.map(line => (decorated ? line.replace(/^\s*\* ?/, '') : line))].map(line => line.trimEnd()).join('\n').trim()
}

/**
 * The notices file for these module ids and the named packages: an entry per
 * npm package, sorted by name, then an entry per own source file with a `/*!`
 * comment, sorted by path. Virtual modules and ids that are not absolute paths
 * are left out. `packageNames` are packages installed in web/node_modules whose
 * code reaches the output without a module in it.
 * The text does not depend on the order of the ids, the date or the checkout path.
 * Throws, naming the module id or package, when a package has no readable package.json for that package.
 */
export function thirdPartyNotices(moduleIds: Iterable<string>, webDir: string, packageNames: Iterable<string> = []): string {
  const realWebDir = resolved(webDir)
  const own = ownPackages(realWebDir)
  const manifests = new Map<string, Manifest>()
  const packages = new Map<string, string>()
  const sources = new Set<string>()
  /** Adds the entry of the package `found`; `reason` names what brought it in, for errors. */
  const addPackage = (found: { root: string, name: string }, reason: string): void => {
    let manifest = manifests.get(found.root)
    if (manifest === undefined) {
      try {
        manifest = readManifest(found.root)
      } catch (cause) {
        throw new Error(`third-party-licenses: cannot read ${found.root}/package.json for ${reason}.`, { cause })
      }
      if (manifest.name !== found.name) throw new Error(`third-party-licenses: ${found.root}/package.json names "${String(manifest.name)}", not "${found.name}", for ${reason}.`)
      manifests.set(found.root, manifest)
    }
    const key = `${found.name} ${typeof manifest.version === 'string' ? oneLine(manifest.version) : 'unknown version'}`
    if (packages.has(key)) return
    const licence = oneLine(licenceField(manifest))
    const field = sourceField(manifest)
    const source = field === undefined ? undefined : oneLine(field)
    packages.set(key, `${key}\nLicense: ${licence}\n${source === undefined ? '' : `Source: ${source}\n`}\n${licenceAndNoticeText(found.root, licence)}`)
  }
  for (const name of packageNames) addPackage({ root: resolved(join(realWebDir, 'node_modules', name)), name }, `package ${name}`)
  for (const id of moduleIds) {
    const path = modulePath(id)
    if (path === undefined) continue
    if (NODE_MODULES.test(path)) {
      const found = packageOf(path)
      if (found === undefined) throw new Error(`third-party-licenses: module ${id} is in node_modules but not in a package.`)
      if (!own.has(found.name)) addPackage(found, `module ${id}`)
    } else if (SOURCE_FILE.test(path) && kindOf(path) === 'file') {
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

type Chunks = Record<string, { type: string, isEntry?: boolean, facadeModuleId?: string | null, modules?: object }>

const chunkModules = (bundle: Chunks): string[] =>
  Object.values(bundle).flatMap(output => (output.type === 'chunk' && output.modules !== undefined ? Object.keys(output.modules) : []))

/** What names a worker build: the module its entry chunk was made from, or else its first output file. */
const workerKey = (bundle: Chunks): string =>
  Object.values(bundle).find(output => output.type === 'chunk' && output.isEntry === true)?.facadeModuleId ?? Object.keys(bundle)[0] ?? ''

/**
 * The plugin that emits third-party-licenses.txt at the root of the build
 * output, and the worker plugins to register as `worker.plugins`. `packages`
 * are listed in every build, for code that reaches the output without passing
 * through Rollup. Vite bundles
 * a worker in its own Rollup build while the main build loads or transforms
 * the module that imports it, which finishes before the main build's
 * generateBundle, so the worker plugins have recorded their modules by then.
 * The modules are kept per worker entry: `vite build --watch` reuses a worker
 * it did not need to rebuild, and then its worker plugins do not run again.
 */
export function thirdPartyLicenses(webDir: string, { packages = [] }: { packages?: readonly string[] } = {}): { plugin: Plugin, workerPlugins: () => Plugin[] } {
  const workerModules = new Map<string, string[]>()
  return {
    plugin: {
      name: 'third-party-licenses',
      apply: 'build',
      generateBundle(_, bundle) {
        const ids = [...chunkModules(bundle), ...[...workerModules.values()].flat()]
        this.emitFile({ type: 'asset', fileName: 'third-party-licenses.txt', source: thirdPartyNotices(ids, webDir, packages) })
      },
    },
    workerPlugins: () => [{
      name: 'third-party-licenses-worker',
      generateBundle(_, bundle) {
        workerModules.set(workerKey(bundle), chunkModules(bundle))
      },
    }],
  }
}
