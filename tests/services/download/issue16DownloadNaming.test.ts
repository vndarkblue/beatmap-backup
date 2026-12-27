import { EventEmitter } from 'events'
import fs from 'fs'
import http from 'http'
import https from 'https'
import os from 'os'
import path from 'path'
import { Readable } from 'stream'
import zlib from 'zlib'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { DefaultBeatmapMirrors } from '../../../src/config/beatmapMirrors'
import {
  buildCanonicalOszFileName,
  downloadFile,
  parseContentDispositionFileName
} from '../../../src/services/download/httpDownloader'
import type { DownloadTask } from '../../../src/services/download/types'
import { parseTitleFromFileName } from '../../../src/utils/beatmapTitle'

function buildMinimalOszArchive(entries: Array<{ name: string; content: string }>): Buffer {
  const localRecords: Buffer[] = []
  const cdRecords: Buffer[] = []
  let currentOffset = 0

  for (const entry of entries) {
    const rawContent = Buffer.from(entry.content, 'utf8')
    const compressed = zlib.deflateRawSync(rawContent)
    const fileNameBuf = Buffer.from(entry.name, 'utf8')

    const localHeader = Buffer.alloc(30)
    localHeader.writeUInt32LE(0x04034b50, 0)
    localHeader.writeUInt16LE(20, 4)
    localHeader.writeUInt16LE(0, 6)
    localHeader.writeUInt16LE(8, 8)
    localHeader.writeUInt32LE(compressed.length, 18)
    localHeader.writeUInt32LE(rawContent.length, 22)
    localHeader.writeUInt16LE(fileNameBuf.length, 26)
    localHeader.writeUInt16LE(0, 28)

    const localRecord = Buffer.concat([localHeader, fileNameBuf, compressed])
    localRecords.push(localRecord)

    const cdHeader = Buffer.alloc(46)
    cdHeader.writeUInt32LE(0x02014b50, 0)
    cdHeader.writeUInt16LE(20, 4)
    cdHeader.writeUInt16LE(20, 6)
    cdHeader.writeUInt16LE(0, 8)
    cdHeader.writeUInt16LE(8, 10)
    cdHeader.writeUInt32LE(compressed.length, 20)
    cdHeader.writeUInt32LE(rawContent.length, 24)
    cdHeader.writeUInt16LE(fileNameBuf.length, 28)
    cdHeader.writeUInt32LE(currentOffset, 42)

    cdRecords.push(Buffer.concat([cdHeader, fileNameBuf]))
    currentOffset += localRecord.length
  }

  const localBuf = Buffer.concat(localRecords)
  const cdBuf = Buffer.concat(cdRecords)

  const eocd = Buffer.alloc(22)
  eocd.writeUInt32LE(0x06054b50, 0)
  eocd.writeUInt16LE(entries.length, 8)
  eocd.writeUInt16LE(entries.length, 10)
  eocd.writeUInt32LE(cdBuf.length, 12)
  eocd.writeUInt32LE(localBuf.length, 16)

  return Buffer.concat([localBuf, cdBuf, eocd])
}

describe('Issue #16 RFC 5987 Content-Disposition & Canonical .osz Naming', () => {
  let tempDir: string

  beforeEach(async () => {
    tempDir = await fs.promises.mkdtemp(path.join(os.tmpdir(), 'issue16-dl-naming-'))
    vi.restoreAllMocks()
  })

  afterEach(async () => {
    vi.restoreAllMocks()
    await fs.promises.rm(tempDir, { recursive: true, force: true })
  })

  // TC-11: RFC 5987 Content-Disposition filename* parsing
  it('TC-11: parses RFC 5987 filename*=UTF-8 headers, prioritizes filename* over fallback filename, and handles malformed encoding safely', () => {
    expect(
      parseContentDispositionFileName(
        "attachment; filename*=UTF-8''182958%20Sasaki%20Sayaka%20-%20Marine%20Blue.osz"
      )
    ).toBe('182958 Sasaki Sayaka - Marine Blue.osz')

    expect(
      parseContentDispositionFileName(
        'attachment; filename="182958.osz"; filename*=UTF-8\'\'182958%20Unicode%20%E6%9B%B2.osz'
      )
    ).toBe('182958 Unicode 曲.osz')

    expect(() =>
      parseContentDispositionFileName("attachment; filename*=UTF-8''182958%ZZBroken.osz")
    ).not.toThrow()
    expect(
      parseContentDispositionFileName("attachment; filename*=UTF-8''182958%ZZBroken.osz")
    ).toContain('182958')
  })

  // TC-12: parseTitleFromFileName handles no-video "n" prefixes and suffixes
  it('TC-12: returns null for pure-ID n-prefixed/suffixed .osz names and strips leading n<id>/<id>n prefixes when title exists', () => {
    expect(parseTitleFromFileName('n182958.osz')).toBeNull()
    expect(parseTitleFromFileName('182958n.osz')).toBeNull()
    expect(parseTitleFromFileName('n182958 (1).osz')).toBeNull()

    expect(parseTitleFromFileName('n182958 Sasaki Sayaka - Marine Blue.osz')).toBe(
      'Sasaki Sayaka - Marine Blue'
    )
    expect(parseTitleFromFileName('182958n - Sasaki Sayaka - Marine Blue.osz')).toBe(
      'Sasaki Sayaka - Marine Blue'
    )
  })

  // TC-13: Nekoha pure-ID .osz download is normalized to "<id> <Artist> - <Title>.osz" from inner .osu metadata
  it('TC-13: renames Nekoha ID-only download ("555666.osz") to "555666 Camellia - Exit This Earth.osz" using inner .osu metadata', async () => {
    const oszBuffer = buildMinimalOszArchive([
      {
        name: 'Camellia - Exit This Earth (Mapper) [Expert].osu',
        content: [
          'osu file format v14',
          '[Metadata]',
          'Title:Exit This Earth',
          'Artist:Camellia',
          'BeatmapSetID:555666'
        ].join('\r\n')
      }
    ])

    vi.spyOn(https, 'request').mockImplementation(
      (_url: unknown, _options: unknown, callback?: (res: http.IncomingMessage) => void) => {
        const fakeReq = new EventEmitter() as unknown as http.ClientRequest
        fakeReq.end = vi.fn().mockReturnThis()
        fakeReq.setTimeout = vi.fn().mockReturnThis()
        fakeReq.destroy = vi.fn()

        const fakeRes = Readable.from([oszBuffer]) as unknown as http.IncomingMessage
        fakeRes.statusCode = 200
        fakeRes.headers = {
          'content-type': 'application/x-osu-beatmap-archive',
          'content-disposition': 'attachment; filename="555666.osz"',
          'content-length': String(oszBuffer.length)
        }
        fakeRes.destroy = vi.fn()

        if (callback) {
          process.nextTick(() => callback(fakeRes))
        }
        return fakeReq
      }
    )

    const nekohaMirror =
      DefaultBeatmapMirrors.find((m) => m.name === 'Nekoha') ?? DefaultBeatmapMirrors[0]
    const task: DownloadTask = {
      id: 't-nekoha-555666',
      beatmapsetId: '555666',
      status: 'downloading',
      progress: 0,
      speed: 0,
      remainingTime: 0,
      noVideo: false,
      mirror: nekohaMirror
    }

    await downloadFile(task, tempDir, () => {})

    expect(task.fileName).toBe('555666 Camellia - Exit This Earth.osz')
    expect(task.beatmapTitle).toBe('Camellia - Exit This Earth')
    expect(task.filePath).toBe(path.join(tempDir, '555666 Camellia - Exit This Earth.osz'))
    expect(fs.existsSync(task.filePath!)).toBe(true)
    expect(fs.existsSync(path.join(tempDir, '555666.osz'))).toBe(false)
    expect(fs.readdirSync(tempDir).some((f) => f.endsWith('.part'))).toBe(false)
  })

  // TC-14: BeatConnect "n"-prefixed .osz normalization and fallback when no metadata exists
  it('TC-14: normalizes "n<id> Artist - Title.osz" to "<id> Artist - Title.osz" and falls back to "<id>.osz" when no metadata exists', async () => {
    expect(buildCanonicalOszFileName('777888', null, 'n777888 Some Artist - Some Song.osz')).toBe(
      '777888 Some Artist - Some Song.osz'
    )

    const emptyZipPayload = Buffer.from('PK\x03\x04')
    vi.spyOn(https, 'request').mockImplementationOnce(
      (_url: unknown, _options: unknown, callback?: (res: http.IncomingMessage) => void) => {
        const fakeReq = new EventEmitter() as unknown as http.ClientRequest
        fakeReq.end = vi.fn().mockReturnThis()
        fakeReq.setTimeout = vi.fn().mockReturnThis()
        fakeReq.destroy = vi.fn()

        const fakeRes = Readable.from([emptyZipPayload]) as unknown as http.IncomingMessage
        fakeRes.statusCode = 200
        fakeRes.headers = {
          'content-type': 'application/octet-stream',
          'content-disposition': 'attachment; filename="n777888 Some Artist - Some Song.osz"',
          'content-length': String(emptyZipPayload.length)
        }
        fakeRes.destroy = vi.fn()

        if (callback) {
          process.nextTick(() => callback(fakeRes))
        }
        return fakeReq
      }
    )

    const taskTitled: DownloadTask = {
      id: 't-bc-777888',
      beatmapsetId: '777888',
      status: 'downloading',
      progress: 0,
      speed: 0,
      remainingTime: 0,
      noVideo: true,
      mirror: DefaultBeatmapMirrors[4]
    }

    await downloadFile(taskTitled, tempDir, () => {})
    expect(taskTitled.fileName).toBe('777888 Some Artist - Some Song.osz')
    expect(fs.existsSync(path.join(tempDir, '777888 Some Artist - Some Song.osz'))).toBe(true)

    // Subcase (b): No Content-Disposition and no .osu metadata inside payload -> "<id>.osz"
    vi.spyOn(https, 'request').mockImplementationOnce(
      (_url: unknown, _options: unknown, callback?: (res: http.IncomingMessage) => void) => {
        const fakeReq = new EventEmitter() as unknown as http.ClientRequest
        fakeReq.end = vi.fn().mockReturnThis()
        fakeReq.setTimeout = vi.fn().mockReturnThis()
        fakeReq.destroy = vi.fn()

        const fakeRes = Readable.from([emptyZipPayload]) as unknown as http.IncomingMessage
        fakeRes.statusCode = 200
        fakeRes.headers = {
          'content-type': 'application/octet-stream',
          'content-length': String(emptyZipPayload.length)
        }
        fakeRes.destroy = vi.fn()

        if (callback) {
          process.nextTick(() => callback(fakeRes))
        }
        return fakeReq
      }
    )

    const taskFallback: DownloadTask = {
      id: 't-fallback-999000',
      beatmapsetId: '999000',
      status: 'downloading',
      progress: 0,
      speed: 0,
      remainingTime: 0,
      noVideo: false,
      mirror: DefaultBeatmapMirrors[0]
    }

    await downloadFile(taskFallback, tempDir, () => {})
    expect(taskFallback.fileName).toBe('999000.osz')
    expect(fs.existsSync(path.join(tempDir, '999000.osz'))).toBe(true)
  })
})
