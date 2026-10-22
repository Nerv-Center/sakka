// @vitest-environment node

import { afterEach, expect, test } from 'vitest'
import { spawn, type ChildProcess } from 'node:child_process'
import { existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { createServer, type Server } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { cleanupWorkerServer, pickWorkerPort, startWorkerServer } from '../e2e/fixtures'

let child: ChildProcess | undefined
let project: string | undefined

test('runs process fixtures without browser networking globals', () => {
  expect(globalThis).not.toHaveProperty('window')
  expect(globalThis).not.toHaveProperty('XMLHttpRequest')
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
  try {
    const port = await pickWorkerPort(9997, 4700)

    expect(port).not.toBe(4700 + 9997)
    const probe = createServer()
    await listenOn(probe, port)
    await new Promise(resolveClose => probe.close(resolveClose))
  } finally {
    await new Promise(resolveClose => held.close(resolveClose))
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
