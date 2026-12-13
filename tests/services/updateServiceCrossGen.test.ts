import crypto from 'crypto'
import { EventEmitter } from 'events'
import fs from 'fs'
import type http from 'http'
import https from 'https'
import os from 'os'
import path from 'path'
import { Readable } from 'stream'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

let mockTempRoot = ''
let mockDownloadsDir = ''
let mockIsPortable = false
const mockAppQuit = vi.fn()
const mockOpenExternal = vi.fn().mockResolvedValue(undefined)
const mockShowItemInFolder = vi.fn()
const mockAutoCheck = vi.fn()
const mockAutoDownload = vi.fn()
const mockQuitAndInstall = vi.fn()
const mockChildUnref = vi.fn()
const mockSpawn = vi.fn(() => ({ unref: mockChildUnref }))

vi.mock('electron', () => ({
  app: {
    getVersion: vi.fn(() => '1.3.2'),
    getPath: vi.fn((key: string) => (key === 'downloads' ? mockDownloadsDir : mockTempRoot)),
    isPackaged: true,
    quit: () => mockAppQuit()
  },
  shell: {
    openExternal: (url: string) => mockOpenExternal(url),
    showItemInFolder: (filePath: string) => mockShowItemInFolder(filePath)
  }
}))

vi.mock('../../src/main/portable', () => ({
  isPortableMode: () => mockIsPortable
}))

vi.mock('electron-updater', () => ({
  autoUpdater: {
    autoDownload: false,
    autoInstallOnAppQuit: false,
    forceDevUpdateConfig: false,
    on: vi.fn(),
    checkForUpdates: (...args: unknown[]) => mockAutoCheck(...args),
    downloadUpdate: (...args: unknown[]) => mockAutoDownload(...args),
    quitAndInstall: (...args: unknown[]) => mockQuitAndInstall(...args)
  }
}))

vi.mock('child_process', () => ({
  default: {
    spawn: (...args: unknown[]) => mockSpawn(...args)
  },
  spawn: (...args: unknown[]) => mockSpawn(...args)
}))

function mockHttpsGetRoutes(
  routes: Record<
    string,
    { status: number; body: Buffer | string; headers?: Record<string, string> }
  >
): void {
  vi.spyOn(https, 'get').mockImplementation(
    (
      urlInput: string | URL | https.RequestOptions,
      optionsOrCb?: https.RequestOptions | ((res: http.IncomingMessage) => void),
      maybeCb?: (res: http.IncomingMessage) => void
    ) => {
      const cb = typeof optionsOrCb === 'function' ? optionsOrCb : maybeCb
      const urlStr = typeof urlInput === 'string' ? urlInput : urlInput.toString()
      const fakeReq = new EventEmitter() as unknown as http.ClientRequest

      const matched = routes[urlStr]
      const payload = matched
        ? Buffer.isBuffer(matched.body)
          ? matched.body
          : Buffer.from(matched.body, 'utf8')
        : Buffer.from('Not Found', 'utf8')
      const statusCode = matched ? matched.status : 404

      const fakeRes = Readable.from([payload]) as unknown as http.IncomingMessage
      fakeRes.statusCode = statusCode
      fakeRes.headers = {
        'content-length': String(payload.length),
        ...(matched?.headers ?? {})
      }

      if (cb) {
        process.nextTick(() => cb(fakeRes))
      }
      return fakeReq
    }
  )
}

describe('UpdateService cross-generation upgrade readiness (Electron v1.3.2 -> osu!backup Rust v2.0.0)', () => {
  const originalPlatform = process.platform

  beforeEach(() => {
    vi.clearAllMocks()
    mockIsPortable = false
    Object.defineProperty(process, 'platform', { value: 'win32' })
    mockTempRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'updater-crossgen-temp-'))
    mockDownloadsDir = path.join(mockTempRoot, 'Downloads')
    fs.mkdirSync(mockDownloadsDir, { recursive: true })
  })

  afterEach(() => {
    vi.restoreAllMocks()
    Object.defineProperty(process, 'platform', { value: originalPlatform })
    fs.rmSync(mockTempRoot, { recursive: true, force: true })
  })

  // TC-15: Dynamic Linux AppImage filename resolution for osu-backup_2.0.0_amd64.AppImage
  it('TC-15: resolves renamed osu-backup AppImage dynamically from latest-linux.yml without hardcoded beatmap-backup prefix', async () => {
    const { default: updateService, extractAppImageFileNameFromYaml } = await import(
      '../../src/services/updateService'
    )

    const appImageBytes = Buffer.from('ELF-mock-osu-backup-rust-appimage-v2')
    const sha512Base64 = crypto.createHash('sha512').update(appImageBytes).digest('base64')
    const linuxYml = [
      'version: 2.0.0',
      'files:',
      '  - url: osu-backup_2.0.0_amd64.AppImage',
      `    sha512: ${sha512Base64}`,
      `    size: ${appImageBytes.length}`,
      'path: osu-backup_2.0.0_amd64.AppImage',
      `sha512: ${sha512Base64}`,
      "releaseDate: '2026-12-20T00:00:00.000Z'"
    ].join('\n')

    expect(extractAppImageFileNameFromYaml(linuxYml)).toBe('osu-backup_2.0.0_amd64.AppImage')

    mockHttpsGetRoutes({
      'https://github.com/vndarkblue/osu-backup/releases/download/v2.0.0/latest-linux.yml': {
        status: 200,
        body: linuxYml
      },
      'https://github.com/vndarkblue/beatmap-backup/releases/download/v2.0.0/latest-linux.yml': {
        status: 200,
        body: linuxYml
      },
      'https://github.com/vndarkblue/osu-backup/releases/download/v2.0.0/osu-backup_2.0.0_amd64.AppImage':
        {
          status: 200,
          body: appImageBytes
        },
      'https://github.com/vndarkblue/beatmap-backup/releases/download/v2.0.0/osu-backup_2.0.0_amd64.AppImage':
        {
          status: 200,
          body: appImageBytes
        }
    })

    const res = await updateService.downloadLinuxAppImage('2.0.0')
    expect(res.success).toBe(true)

    const expectedDest = path.join(mockDownloadsDir, 'osu-backup_2.0.0_amd64.AppImage')
    expect(fs.existsSync(expectedDest)).toBe(true)
    expect(fs.readFileSync(expectedDest)).toEqual(appImageBytes)
  })

  // TC-16: GitHub Releases API fallback discovery when latest.yml is absent
  it('TC-16: falls back to GitHub Releases API (osu-backup) when electron-updater fails to find latest.yml', async () => {
    const { default: updateService } = await import('../../src/services/updateService')
    const events: unknown[] = []
    const unsubscribe = updateService.addListener((evt) => events.push(evt))

    try {
      mockAutoCheck.mockRejectedValueOnce(
        new Error('Cannot find latest.yml in the latest release artifacts')
      )

      const setupBytes = Buffer.from('MZ-mock-tauri-nsis-installer-v2.0.0')
      const sha256Hex = crypto.createHash('sha256').update(setupBytes).digest('hex')

      mockHttpsGetRoutes({
        'https://api.github.com/repos/vndarkblue/osu-backup/releases/latest': {
          status: 200,
          body: JSON.stringify({
            tag_name: 'v2.0.0',
            html_url: 'https://github.com/vndarkblue/osu-backup/releases/tag/v2.0.0',
            body: 'Welcome to osu!backup (Rust Edition)',
            published_at: '2026-12-20T10:00:00Z',
            assets: [
              {
                name: 'osu-backup_2.0.0_x64-setup.exe',
                browser_download_url:
                  'https://github.com/vndarkblue/osu-backup/releases/download/v2.0.0/osu-backup_2.0.0_x64-setup.exe',
                size: setupBytes.length,
                digest: `sha256:${sha256Hex}`
              }
            ]
          })
        }
      })

      const checkRes = await updateService.checkForUpdates()
      expect(checkRes.hasUpdate).toBe(true)
      expect(checkRes.latestVersion).toBe('2.0.0')
      expect(checkRes.releaseNotes).toContain('osu!backup (Rust Edition)')
      expect(events).toContainEqual(
        expect.objectContaining({
          event: 'updateAvailable',
          data: expect.objectContaining({
            hasUpdate: true,
            latestVersion: '2.0.0'
          })
        })
      )
    } finally {
      unsubscribe()
    }
  })

  // TC-17: Fallback SHA-256 verification (pass & fail-closed on mismatch or missing digest)
  it('TC-17: verifies SHA-256 digest on fallback Windows installer download and fails closed on mismatch or missing digest', async () => {
    const { default: updateService, verifySha256Checksum } = await import(
      '../../src/services/updateService'
    )

    const setupBytes = Buffer.from('MZ-verified-tauri-nsis-installer-payload')
    const sha256Buf = crypto.createHash('sha256').update(setupBytes).digest()
    const sha256Hex = sha256Buf.toString('hex')

    expect(verifySha256Checksum(sha256Buf, `sha256:${sha256Hex}`)).toBe(true)
    expect(verifySha256Checksum(sha256Buf, sha256Hex.toUpperCase())).toBe(true)
    expect(verifySha256Checksum(sha256Buf, 'sha256:deadbeef')).toBe(false)

    // Subcase (b1): Corrupted payload fails closed and cleans up file
    mockAutoCheck.mockRejectedValueOnce(new Error('Cannot find latest.yml'))
    const installerUrl =
      'https://github.com/vndarkblue/osu-backup/releases/download/v2.0.0/osu-backup_2.0.0_x64-setup.exe'
    mockHttpsGetRoutes({
      'https://api.github.com/repos/vndarkblue/osu-backup/releases/latest': {
        status: 200,
        body: JSON.stringify({
          tag_name: 'v2.0.0',
          assets: [
            {
              name: 'osu-backup_2.0.0_x64-setup.exe',
              browser_download_url: installerUrl,
              size: setupBytes.length,
              digest: 'sha256:0000000000000000000000000000000000000000000000000000000000000000'
            }
          ]
        })
      },
      [installerUrl]: {
        status: 200,
        body: setupBytes
      }
    })

    await updateService.checkForUpdates()
    const badDownload = await updateService.downloadUpdate()
    expect(badDownload.success).toBe(false)
    expect(
      fs.existsSync(path.join(mockTempRoot, 'osu-backup-updater', 'osu-backup_2.0.0_x64-setup.exe'))
    ).toBe(false)

    // Subcase (b2): Missing digest fails closed
    mockAutoCheck.mockRejectedValueOnce(new Error('Cannot find latest.yml'))
    mockHttpsGetRoutes({
      'https://api.github.com/repos/vndarkblue/osu-backup/releases/latest': {
        status: 200,
        body: JSON.stringify({
          tag_name: 'v2.0.0',
          assets: [
            {
              name: 'osu-backup_2.0.0_x64-setup.exe',
              browser_download_url: installerUrl,
              size: setupBytes.length,
              digest: null
            }
          ]
        })
      },
      [installerUrl]: {
        status: 200,
        body: setupBytes
      }
    })

    await updateService.checkForUpdates()
    const missingDigestDownload = await updateService.downloadUpdate()
    expect(missingDigestDownload.success).toBe(false)

    // Subcase (a): Valid SHA-256 digest succeeds and emits updateDownloaded
    const events: unknown[] = []
    const unsubscribe = updateService.addListener((e) => events.push(e))
    try {
      mockAutoCheck.mockRejectedValueOnce(new Error('Cannot find latest.yml'))
      mockHttpsGetRoutes({
        'https://api.github.com/repos/vndarkblue/osu-backup/releases/latest': {
          status: 200,
          body: JSON.stringify({
            tag_name: 'v2.0.0',
            assets: [
              {
                name: 'osu-backup_2.0.0_x64-setup.exe',
                browser_download_url: installerUrl,
                size: setupBytes.length,
                digest: `sha256:${sha256Hex}`
              }
            ]
          })
        },
        [installerUrl]: {
          status: 200,
          body: setupBytes
        }
      })

      await updateService.checkForUpdates()
      const okDownload = await updateService.downloadUpdate()
      expect(okDownload.success).toBe(true)
      expect(events).toContainEqual({
        event: 'updateDownloaded',
        data: { version: '2.0.0' }
      })
    } finally {
      unsubscribe()
    }
  })

  // TC-18: Fallback installer detached handoff on installUpdate()
  it('TC-18: spawns the checksum-verified fallback installer detached and quits Electron on installUpdate()', async () => {
    const { default: updateService } = await import('../../src/services/updateService')

    const setupBytes = Buffer.from('MZ-handoff-installer-v2.0.0')
    const sha256Hex = crypto.createHash('sha256').update(setupBytes).digest('hex')
    const installerUrl =
      'https://github.com/vndarkblue/osu-backup/releases/download/v2.0.0/osu-backup_2.0.0_x64-setup.exe'

    mockAutoCheck.mockRejectedValueOnce(new Error('Cannot find latest.yml'))
    mockHttpsGetRoutes({
      'https://api.github.com/repos/vndarkblue/osu-backup/releases/latest': {
        status: 200,
        body: JSON.stringify({
          tag_name: 'v2.0.0',
          assets: [
            {
              name: 'osu-backup_2.0.0_x64-setup.exe',
              browser_download_url: installerUrl,
              size: setupBytes.length,
              digest: `sha256:${sha256Hex}`
            }
          ]
        })
      },
      [installerUrl]: {
        status: 200,
        body: setupBytes
      }
    })

    await updateService.checkForUpdates()
    const dlRes = await updateService.downloadUpdate()
    expect(dlRes.success).toBe(true)

    updateService.installUpdate()

    expect(mockSpawn).toHaveBeenCalledTimes(1)
    expect(mockSpawn).toHaveBeenCalledWith(
      expect.stringContaining('osu-backup_2.0.0_x64-setup.exe'),
      [],
      expect.objectContaining({ detached: true, stdio: 'ignore' })
    )
    expect(mockChildUnref).toHaveBeenCalledTimes(1)
    expect(mockQuitAndInstall).not.toHaveBeenCalled()
    expect(mockAppQuit).toHaveBeenCalledTimes(1)
  })

  // TC-19: Adversarial path-traversal & external URL protocol guard (Red Line #3)
  it('TC-19: confines traversal asset filenames strictly inside target root and blocks non-HTTP(S) release URLs', async () => {
    const { default: updateService } = await import('../../src/services/updateService')

    const evilBytes = Buffer.from('MZ-traversal-attempt')
    const sha256Hex = crypto.createHash('sha256').update(evilBytes).digest('hex')
    const evilUrl = 'https://github.com/vndarkblue/osu-backup/releases/download/v2.0.0/evil.exe'

    mockAutoCheck.mockRejectedValueOnce(new Error('Cannot find latest.yml'))
    mockHttpsGetRoutes({
      'https://api.github.com/repos/vndarkblue/osu-backup/releases/latest': {
        status: 200,
        body: JSON.stringify({
          tag_name: 'v2.0.0',
          html_url: 'file:///C:/Windows/System32/cmd.exe',
          assets: [
            {
              name: '../../escaped-setup.exe',
              browser_download_url: evilUrl,
              size: evilBytes.length,
              digest: `sha256:${sha256Hex}`
            }
          ]
        })
      },
      [evilUrl]: {
        status: 200,
        body: evilBytes
      }
    })

    const checkRes = await updateService.checkForUpdates()
    expect(checkRes.hasUpdate).toBe(true)

    const dlRes = await updateService.downloadUpdate()
    // Either rejects traversal outright OR safely strips directory components via basename inside osu-backup-updater
    if (dlRes.success) {
      expect(
        fs.existsSync(path.join(mockTempRoot, 'osu-backup-updater', 'escaped-setup.exe'))
      ).toBe(true)
    }
    // Must NEVER write outside mockTempRoot/osu-backup-updater
    expect(fs.existsSync(path.resolve(mockTempRoot, '..', 'escaped-setup.exe'))).toBe(false)
    expect(fs.existsSync(path.join(mockTempRoot, 'escaped-setup.exe'))).toBe(false)

    // Non-HTTP(S) html_url from remote payload must never be forwarded to shell.openExternal
    await updateService.openReleasePage()
    expect(mockOpenExternal).toHaveBeenCalled()
    for (const call of mockOpenExternal.mock.calls) {
      expect(String(call[0])).toMatch(/^https?:\/\//i)
    }
  })
})
