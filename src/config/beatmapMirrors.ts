export interface BeatmapMirror {
  name: string
  webUrl: string
  supportsNoVideo?: boolean
}

export const DefaultBeatmapMirrors: BeatmapMirror[] = [
  {
    name: 'catboy.best',
    webUrl: 'https://catboy.best/',
    supportsNoVideo: true
  },
  {
    name: 'NeriNyan',
    webUrl: 'https://nerinyan.moe/',
    supportsNoVideo: true
  },
  {
    name: 'osu.direct',
    webUrl: 'https://osu.direct/',
    supportsNoVideo: true
  },
  {
    name: 'Nekoha',
    webUrl: 'https://mirror.nekoha.moe/',
    supportsNoVideo: true
  },
  {
    name: 'Sayobot',
    webUrl: 'https://sayobot.cn/',
    supportsNoVideo: true
  },
  {
    name: 'BeatConnect',
    webUrl: 'https://beatconnect.io/',
    supportsNoVideo: true
  }
]
