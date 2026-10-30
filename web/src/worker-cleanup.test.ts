// @vitest-environment node

import { afterEach, expect, test, vi } from 'vitest'
import { spawn, type ChildProcess } from 'node:child_process'
import { EventEmitter } from 'node:events'
import { existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { createServer, type AddressInfo, type Server, type Socket } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { cleanupWorkerServer, pickWorkerPort, startWorkerServer, waitForServer, workerOperatorSql } from '../e2e/fixtures'

let child: ChildProcess | undefined
let project: string | undefined

test('runs process fixtures without browser networking globals', () => {
  expect(globalThis).not.toHaveProperty('window')
  expect(globalThis).not.toHaveProperty('XMLHttpRequest')
})

test('seeds operator authority only for the worker administrator', async () => {
  // Node 22 emits this warning while loading its built-in SQLite test database;
  // newer supported Node versions load the same API without a warning.
  const warning = vi.spyOn(process, 'emitWarning').mockImplementation(() => {})
  try {
    const { DatabaseSync } = await import('node:sqlite')
    const db = new DatabaseSync(':memory:')
    try {
      db.exec('CREATE TABLE users (id INTEGER PRIMARY KEY, role TEXT NOT NULL)')
      db.exec('CREATE TABLE operator_permissions (user_id INTEGER PRIMARY KEY REFERENCES users(id), assigned_at INTEGER NOT NULL)')
      db.exec("INSERT INTO users VALUES (1, 'admin'), (2, 'user'), (3, 'admin')")

      db.exec(workerOperatorSql(1))
      db.exec(workerOperatorSql(2))
      db.exec(workerOperatorSql(99))
      db.exec(workerOperatorSql(1))

      expect(db.prepare('SELECT user_id FROM operator_permissions').all().map(row => row.user_id)).toEqual([1])
      expect(db.prepare('SELECT assigned_at FROM operator_permissions WHERE user_id = 1').get()?.assigned_at).toBeGreaterThan(0)
      expect([[], [['SQLite is an experimental feature and might change at any time', 'ExperimentalWarning']]])
        .toContainEqual(warning.mock.calls.map(call => call.slice(0, 2)))
    } finally {
      db.close()
    }
  } finally {
    warning.mockRestore()
  }
})

test('rejects invalid worker account IDs before creating SQL', () => {
  for (const id of [0, -1, 1.5, Number.NaN, Number.POSITIVE_INFINITY]) {
    expect(() => workerOperatorSql(id)).toThrow(/Invalid worker administrator ID/)
  }
})

afterEach(() => {
  if (child?.exitCode === null && child.signalCode === null) child.kill()
  if (project && existsSync(project)) rmSync(project, { recursive: true, force: true })
})

test('stops the exact worker process before removing its owned temp project', async () => {
  project = mkdtempSync(join(tmpdir(), 'sakka-e2e-w9999-'))
  writeFileSync(join(project, 'owned-marker'), 'owned')
  child = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { cwd: project })

  await cleanupWorkerServer(child, project)

  expect(child.exitCode !== null || child.signalCode !== null).toBe(true)
  expect(existsSync(project)).toBe(false)
})

test('removes the owned temp project when the worker process does not exit', async () => {
  project = mkdtempSync(join(tmpdir(), 'sakka-e2e-w9997-'))
  writeFileSync(join(project, 'owned-marker'), 'owned')
  // kill() is sent but 'exit' never comes, as when a driver holds the process on Windows.
  const stuck = Object.assign(new EventEmitter(), { pid: 424242, exitCode: null, signalCode: null, kill: () => true })

  await expect(cleanupWorkerServer(stuck as unknown as ChildProcess, project, 100)).rejects.toThrow(/process 424242 did not exit within 100ms/)
  expect(existsSync(project)).toBe(false)
})

test('removes the owned temp project when a worker process fails to spawn', async () => {
  project = mkdtempSync(join(tmpdir(), 'sakka-e2e-w9999-'))
  child = spawn(join(project, 'missing-server.exe'), [], { cwd: project })
  await new Promise<void>(resolve => child!.once('error', () => resolve()))

  await cleanupWorkerServer(child, project)

  expect(existsSync(project)).toBe(false)
})

function listenOn(server: Server, port: number): Promise<void> {
  return new Promise((resolveListen, rejectListen) => {
    server.once('error', rejectListen)
    server.listen(port, '127.0.0.1', () => resolveListen())
  })
}

test('skips a port that an earlier server still listens on', async () => {
  // A killed server that cannot finish exiting can keep its listening socket.
  const held = createServer()
  await listenOn(held, 4700 + 9997)
  const warning = vi.spyOn(console, 'warn').mockImplementation(() => {})
  try {
    const port = await pickWorkerPort(9997, 4700)

    expect(port).not.toBe(4700 + 9997)
    expect(warning.mock.calls).toEqual([[`worker 9997: port 14697 is in use, using ${port}`]])
    const probe = createServer()
    await listenOn(probe, port)
    await new Promise(resolveClose => probe.close(resolveClose))
  } finally {
    warning.mockRestore()
    await new Promise(resolveClose => held.close(resolveClose))
  }
})

test('gives up on a listener that accepts connections but never answers', async () => {
  const sockets: Socket[] = []
  const silent = createServer(socket => { sockets.push(socket) })
  await listenOn(silent, 0)
  const { port } = silent.address() as AddressInfo
  try {
    const started = Date.now()

    await expect(waitForServer(`http://127.0.0.1:${port}/api/settings`, 1_000, () => null))
      .rejects.toThrow(/did not start within 1000ms .*no response within/)
    expect(Date.now() - started).toBeLessThan(3_000)
  } finally {
    for (const socket of sockets) socket.destroy()
    await new Promise(resolveClose => silent.close(resolveClose))
  }
})

test('propagates a build failure and removes only its new worker project', async () => {
  const prefix = 'sakka-e2e-w9998-'
  const workerProjects = () => readdirSync(tmpdir()).filter(name => name.startsWith(prefix)).sort()
  const before = workerProjects()
  const priorBinary = process.env.SAKKA_E2E_BINARY
  process.env.SAKKA_E2E_BINARY = process.execPath
  try {
    await expect(startWorkerServer(9998)).rejects.toThrow(/Command failed/)
    expect(workerProjects()).toEqual(before)
  } finally {
    if (priorBinary === undefined) delete process.env.SAKKA_E2E_BINARY
    else process.env.SAKKA_E2E_BINARY = priorBinary
  }
})
