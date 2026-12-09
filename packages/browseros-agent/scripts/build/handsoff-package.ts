#!/usr/bin/env bun
/**
 * Packages Juno for Windows: Juno's own claw-server (signed), Juno's UI, and the `juno.exe`
 * launcher that runs both on top of the installed BrowserOS neo
 * (see crates/handsoff_launcher for why the launcher, not neo, starts the server).
 *
 *   bun run package:juno
 *
 * Output: target/handsoff-package/Juno/ (install folder) and Juno-windows-x64.zip.
 *
 * Nothing hosted is baked in: analytics and error-reporting keys are removed from every build
 * step's environment, and the server is built without the staging billing feature.
 *
 * Signing key: an Ed25519 PKCS#8 PEM at JUNO_SIGNING_KEY, or ~/.juno-release/ed25519.pem,
 * created on first run. It must stay outside the repository; back it up. The launcher only
 * starts servers signed by the key whose public half was compiled into it.
 */
import { spawnSync } from 'node:child_process'
import {
  createPrivateKey,
  createPublicKey,
  generateKeyPairSync,
  type KeyObject,
  sign,
} from 'node:crypto'
import {
  cpSync,
  existsSync,
  mkdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { homedir } from 'node:os'
import { dirname, join, relative, resolve } from 'node:path'

const root = resolve(import.meta.dir, '../..')
const repoRoot = resolve(root, '../..')
const outDir = join(root, 'target', 'handsoff-package')
const appDir = join(outDir, 'Juno')
const zipName = 'Juno-windows-x64.zip'
const packagingDir = join(root, 'crates', 'handsoff_launcher', 'packaging')

// Hosted switches that must never be compiled into a Juno build.
const SCRUBBED_ENV = [
  'CLAW_POSTHOG_KEY',
  'CLAW_POSTHOG_HOST',
  'CLAW_SENTRY_DSN',
  'VITE_CLAW_POSTHOG_KEY',
  'VITE_CLAW_POSTHOG_HOST',
  'VITE_PUBLIC_POSTHOG_KEY',
  'VITE_PUBLIC_POSTHOG_HOST',
  'VITE_PUBLIC_SENTRY_DSN',
  'SENTRY_AUTH_TOKEN',
  'SENTRY_DSN',
  'POSTHOG_API_KEY',
  'BROWSERCLAW_HOSTED_MODE',
  'VITE_BROWSEROS_CLAW_API_URL',
]

function buildEnv(extra: Record<string, string> = {}): NodeJS.ProcessEnv {
  const env = { ...process.env }
  for (const key of SCRUBBED_ENV) delete env[key]
  return { ...env, ...extra }
}

function run(
  command: string,
  args: string[],
  cwd: string,
  env = buildEnv(),
): void {
  console.log(
    `\n> ${command} ${args.join(' ')}  (${relative(root, cwd) || '.'})`,
  )
  const result = spawnSync(command, args, { cwd, env, stdio: 'inherit' })
  if (result.status !== 0) {
    throw new Error(`${command} ${args.join(' ')} failed (${result.status})`)
  }
}

function signingKey(): KeyObject {
  const path = resolve(
    process.env.JUNO_SIGNING_KEY ||
      join(homedir(), '.juno-release', 'ed25519.pem'),
  )
  if (!relative(repoRoot, path).startsWith('..')) {
    throw new Error(`The signing key must live outside the repository: ${path}`)
  }
  if (!existsSync(path)) {
    const { privateKey } = generateKeyPairSync('ed25519')
    mkdirSync(dirname(path), { recursive: true })
    writeFileSync(path, privateKey.export({ type: 'pkcs8', format: 'pem' }), {
      mode: 0o600,
    })
    console.warn(
      `\nCreated Juno's release signing key at ${path}.\nBack it up: launchers built from now on only trust servers signed with it.`,
    )
  }
  return createPrivateKey(readFileSync(path))
}

function publicKeyHex(key: KeyObject): string {
  const jwk = createPublicKey(key).export({ format: 'jwk' })
  if (!jwk.x) throw new Error('Signing key is not an Ed25519 key')
  return Buffer.from(jwk.x, 'base64url').toString('hex')
}

function main(): void {
  if (process.platform !== 'win32') {
    throw new Error(
      'Juno packaging targets Windows for now; run it on Windows.',
    )
  }
  const key = signingKey()
  const publicHex = publicKeyHex(key)

  run('cargo', ['build', '--release', '-p', 'claw-server'], root)
  run('bun', ['run', 'build'], join(root, 'apps', 'claw-app'))
  run(
    'cargo',
    ['build', '--release', '-p', 'handsoff_launcher'],
    root,
    buildEnv({ HANDSOFF_RELEASE_PUBKEY: publicHex }),
  )

  rmSync(outDir, { recursive: true, force: true })
  mkdirSync(join(appDir, 'server', 'resources'), { recursive: true })

  const server = join(appDir, 'server', 'browseros-claw-server-rs.exe')
  cpSync(
    join(root, 'target', 'release', 'browseros-claw-server-rs.exe'),
    server,
  )
  writeFileSync(
    `${server}.sig`,
    sign(null, readFileSync(server), key).toString('hex'),
  )
  cpSync(
    join(root, 'apps', 'claw-app', 'dist', 'chrome-mv3'),
    join(appDir, 'ui'),
    {
      recursive: true,
    },
  )
  cpSync(join(root, 'target', 'release', 'juno.exe'), join(appDir, 'juno.exe'))
  for (const file of ['install.ps1', 'uninstall.ps1', 'README.txt']) {
    cpSync(join(packagingDir, file), join(appDir, file))
  }
  // AGPL-3.0: the licence travels with every copy.
  cpSync(join(repoRoot, 'LICENSE'), join(appDir, 'LICENSE.txt'))

  // The packaged launcher must accept the packaged server, or the person gets nothing.
  run(join(appDir, 'juno.exe'), ['--verify'], appDir)

  run('tar', ['-a', '-c', '-f', zipName, 'Juno'], outDir)
  console.log(`\nJuno packaged:\n  ${appDir}\n  ${join(outDir, zipName)}`)
  console.log(`Release public key: ${publicHex}`)
}

try {
  main()
} catch (error) {
  const message = error instanceof Error ? error.message : String(error)
  console.error(`\n✗ ${message}\n`)
  process.exit(1)
}
