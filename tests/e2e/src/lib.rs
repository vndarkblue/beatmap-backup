//! E2E Test Suite Shared Utilities for osu!backup
#![allow(
    clippy::missing_errors_doc,
    clippy::must_use_candidate,
    clippy::uninlined_format_args
)]

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

/// Creates a mock osu!stable directory structure for disaster recovery and scanning tests.
pub struct MockStableEnv {
    pub root: TempDir,
}

impl MockStableEnv {
    pub fn new() -> std::io::Result<Self> {
        let root = TempDir::new()?;
        let path = root.path();

        fs::create_dir_all(path.join("Songs"))?;
        fs::create_dir_all(path.join("Skins"))?;
        fs::create_dir_all(path.join("Data").join("r"))?;
        fs::create_dir_all(path.join("Replays"))?;

        // Create a default config file
        let cfg_path = path.join("osu!.TestUser.cfg");
        fs::write(
            &cfg_path,
            "BeatmapDirectory = Songs\r\nSkin = Default\r\nSkinDir = Default\r\n",
        )?;

        Ok(Self { root })
    }

    pub fn path(&self) -> &Path {
        self.root.path()
    }

    pub fn songs_dir(&self) -> PathBuf {
        self.path().join("Songs")
    }

    pub fn skins_dir(&self) -> PathBuf {
        self.path().join("Skins")
    }

    pub fn replays_dir(&self) -> PathBuf {
        self.path().join("Data").join("r")
    }

    /// Helper to install a mock skin with skin.ini
    pub fn install_mock_skin(
        &self,
        name: &str,
        is_universal: bool,
        has_json: bool,
    ) -> std::io::Result<PathBuf> {
        let skin_path = self.skins_dir().join(name);
        fs::create_dir_all(&skin_path)?;

        if is_universal {
            let ini_content = format!(
                "[General]\nName: {}\nAuthor: TestMapper\nVersion: 2.5\n",
                name
            );
            fs::write(skin_path.join("skin.ini"), ini_content)?;
        }

        if has_json {
            let json_content = r#"{"name": "LazerSkin", "version": "1.0"}"#;
            fs::write(skin_path.join("skin.json"), json_content)?;
        }

        // Add dummy texture/sound
        fs::write(skin_path.join("cursor.png"), b"FAKE_PNG_BYTES")?;
        fs::write(skin_path.join("combobreak.wav"), b"FAKE_WAV_BYTES")?;

        Ok(skin_path)
    }

    /// Helper to install a mock beatmapset folder into Songs
    pub fn install_mock_beatmapset(
        &self,
        folder_name: &str,
        map_id: i32,
        set_id: i32,
        diff_name: &str,
    ) -> std::io::Result<PathBuf> {
        let set_path = self.songs_dir().join(folder_name);
        fs::create_dir_all(&set_path)?;

        let osu_content = format!(
            "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:Test Title\nArtist:Test Artist\nCreator:TestMapper\nVersion:{}\nBeatmapID:{}\nBeatmapSetID:{}\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:8\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,2,0,60,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
            diff_name, map_id, set_id
        );
        fs::write(
            set_path.join(format!(
                "Test Artist - Test Title (TestMapper) [{}].osu",
                diff_name
            )),
            osu_content,
        )?;
        fs::write(set_path.join("audio.mp3"), b"FAKE_AUDIO_DATA")?;

        Ok(set_path)
    }
}

/// Creates a mock osu!lazer directory structure.
pub struct MockLazerEnv {
    pub root: TempDir,
}

impl MockLazerEnv {
    pub fn new() -> std::io::Result<Self> {
        let root = TempDir::new()?;
        let path = root.path();

        fs::create_dir_all(path.join("files"))?;

        // storage.ini on root without section header
        let storage_ini_path = path.join("storage.ini");
        fs::write(
            &storage_ini_path,
            format!("FullPath = {}\r\n", path.to_string_lossy()),
        )?;

        Ok(Self { root })
    }

    pub fn path(&self) -> &Path {
        self.root.path()
    }
}

/// Helper to create a valid `.osz` archive with safe relative entries.
pub fn create_test_osz_archive(
    target_path: &Path,
    artist: &str,
    title: &str,
    diff_name: &str,
) -> std::io::Result<()> {
    let file = File::create(target_path)?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let osu_filename = format!("{} - {} (TestMapper) [{}].osu", artist, title, diff_name);
    zip.start_file(osu_filename, options)?;
    let osu_content = format!(
        "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:{}\nArtist:{}\nCreator:TestMapper\nVersion:{}\n\n[TimingPoints]\n0,500,4,2,0,60,1,0\n",
        title, artist, diff_name
    );
    zip.write_all(osu_content.as_bytes())?;

    zip.start_file("audio.mp3", options)?;
    zip.write_all(b"FAKE_AUDIO_DATA_FOR_ZIP")?;

    zip.finish()?;
    Ok(())
}

/// Helper to create a valid `.osk` archive.
pub fn create_test_osk_archive(target_path: &Path, skin_name: &str) -> std::io::Result<()> {
    let file = File::create(target_path)?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    zip.start_file("skin.ini", options)?;
    let ini_content = format!(
        "[General]\nName: {}\nAuthor: TestAuthor\nVersion: 2.5\n",
        skin_name
    );
    zip.write_all(ini_content.as_bytes())?;

    zip.start_file("cursor.png", options)?;
    zip.write_all(b"FAKE_CURSOR_DATA")?;

    zip.finish()?;
    Ok(())
}
