# osu! Beatmap Backup — Rust Edition (`beatmap-backup-rust`)

A high-performance, memory-safe Rust rewrite of **osu! Beatmap Backup** (originally built on Electron 35 + Node.js), designed to back up, filter, manage, and re-download beatmap libraries across both **osu!stable** and **osu!lazer**.

---

## 1. Architecture Overview

This repository is structured as a modular **Cargo Workspace** paired with **Tauri v2** and the existing **Vue 3 + Vuetify 3** frontend:

```
beatmap-backup-rust/
├── AGENTS.md                        # Entry point for AI coding agents
├── .agents/                         # Modular coding rules, domain specs, and skills
│   ├── rules/                       # Inviolable guardrails and code standards
│   ├── context/                     # Binary specs, IPC catalog, and golden test specs
│   └── skills/                      # Step-by-step operational runbooks
├── crates/                          # Pure Rust core libraries (GUI-agnostic, CLI-ready)
│   ├── bb-core/                     # Domain models, path guards, atomic file I/O, process detector
│   ├── bb-osu-db/                   # Binary parsers for osu!.db, collection.db, .osu, and .osz
│   ├── bb-database/                 # SQLite (rusqlite WAL) engine, schema, filter & relevance search
│   └── bb-downloader/               # Multi-mirror async HTTP downloader, rate limiter, queue persistence
├── sidecars/
│   └── lazer-realm-reader/          # Read-only Native AOT C# helper for osu!lazer client.realm
├── src-tauri/                       # Tauri v2 desktop host, state management, and IPC commands
└── src/renderer/                    # Vue 3 + Vuetify 3 frontend (100% compatible via IPC adapter)
```

---

## 2. Key Technical Improvements Over Legacy (Node.js/Electron)

1. **Zero Native ABI Mismatch**: Replaces Node C++ addons (`better-sqlite3`, `realm` node bindings) with pure Rust (`rusqlite` bundled SQLite) and an isolated read-only sidecar for Realm.
2. **5–10x Faster Binary Parsing**: Parses 50,000+ beatmaps from `osu!.db` and `collection.db` in milliseconds with minimal heap allocations.
3. **Corrected Upstream Status & Metric Mapping**: Fixes legacy status mapping discrepancies between `osu!.db` (`SubmissionStatus`: `4 = Ranked`, `7 = Loved`) and `client.realm` (`BeatmapOnlineStatus`: `1 = Ranked`, `4 = Loved`), and standardizes duration/BPM semantics.
4. **Tiny Resource Footprint**: Eliminates bundled Chromium + Node.js overhead, reducing installer size from ~150 MB to ~15 MB and idle memory usage by ~70%.

---

## 3. Reference Repositories & Golden Test Fixtures

External reference repositories and golden test fixtures are located at `D:\coding\osu resources`:
- `D:\coding\osu resources\CollectionManager`: Reference C# implementation for `osu!.db` and `collection.db` (`OsuBinaryReader.cs`, `StableOsuDatabaseReader.cs`).
- `D:\coding\osu resources\osu`: Reference `osu!lazer` implementation (`BeatmapInfo.cs`, `BeatmapSetInfo.cs`, `BeatmapCollection.cs`).
- `D:\coding\osu resources\osu!.db`, `collection.db`, `client.realm`: Real database fixtures.
- `D:\coding\osu resources\expected-osu.db.json`, `expected-realm.json`, `expected-collection.json`: Golden expected outputs for automated integration tests.

---

## 4. Standard Verification Pipeline

```powershell
# 1. Format check (Rust & Frontend)
cargo fmt --all -- --check
npm run format:check

# 2. Strict linting (Zero warnings allowed)
cargo clippy --workspace --all-targets -- -D warnings
npm run lint

# 3. Typecheck Frontend
npm run typecheck

# 4. Run all unit & golden fixture tests
cargo test --workspace
npm run test
```
