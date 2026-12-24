//! Transactional directory bundle staging (`.partial` RAII guard) and source-namespaced
//! path allocation (`{beatmaps,skins,replays}/{stable,lazer}/`) for Spec `001`.

use crate::error::FsError;
use bb_core::models::backup::ClientSourceType;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Nhóm thư mục tài nguyên bên trong gói Bundle (`FR-03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BundleAssetCategory {
    Beatmaps,
    Skins,
    Replays,
}

impl BundleAssetCategory {
    /// Tên thư mục con viết thường 100% để tương thích mọi hệ thống file phân biệt hoa/thường (Linux `ext4`).
    #[must_use]
    pub const fn as_dir_name(self) -> &'static str {
        match self {
            Self::Beatmaps => "beatmaps",
            Self::Skins => "skins",
            Self::Replays => "replays",
        }
    }
}

/// RAII Guard quản lý thư mục tạm `osu!backup_<timestamp>.partial` (`FR-02`).
///
/// ## Mục tiêu hành vi (`TC-01` → `TC-04`)
/// 1. Luôn tạo thư mục con mới bên trong `parent_dir`, tuyệt đối không ghi trực tiếp vào `parent_dir`
///    kể cả khi `parent_dir` có tên bắt đầu bằng `backup_` hoặc `osu!backup` (`TC-02`).
/// 2. Mọi tệp trong phiên xuất được ghi vào `self.partial_root()` (`osu!backup_<ts>.partial`).
/// 3. Chỉ khi gọi `self.commit()` thành công ở bước cuối cùng thì `.partial` mới được đổi tên
///    thành thư mục chính thức `osu!backup_<ts>` (hoặc gắn hậu tố `-2`, `-3`... nếu đã tồn tại `TC-04`).
/// 4. Nếu hàm bên ngoài thoát sớm ở bất kỳ dấu `?` nào (Cancel / lỗi hệ thống) mà chưa gọi `commit()`,
///    Rust tự động chạy `Drop::drop` để xóa sạch toàn bộ cây thư mục `.partial` (`TC-03`).
#[derive(Debug)]
pub struct StagingBundleGuard {
    partial_dir: PathBuf,
    final_dir: PathBuf,
    committed: bool,
}

impl StagingBundleGuard {
    /// Khởi tạo thư mục tạm `<parent_dir>/osu!backup_<timestamp_tag>.partial`.
    ///
    /// # Errors
    /// Trả về `FsError::Io` nếu không thể tạo thư mục `.partial` bên trong `parent_dir`.
    pub fn create(parent_dir: &Path, timestamp_tag: &str) -> Result<Self, FsError> {
        let partial_dir = parent_dir.join(format!("osu!backup_{timestamp_tag}.partial"));
        let final_dir = parent_dir.join(format!("osu!backup_{timestamp_tag}"));

        if partial_dir.exists() {
            std::fs::remove_dir_all(&partial_dir)?;
        }
        std::fs::create_dir_all(&partial_dir)?;

        Ok(Self {
            partial_dir,
            final_dir,
            committed: false,
        })
    }

    /// Trả về đường dẫn mượn (`&Path`) trỏ tới thư mục tạm `.partial` đang mở.
    #[must_use]
    pub fn partial_root(&self) -> &Path {
        self.partial_dir.as_path()
    }

    /// Trả về đường dẫn mượn (`&Path`) dự kiến của thư mục đích `osu!backup_<timestamp_tag>`.
    #[must_use]
    pub fn expected_final_dir(&self) -> &Path {
        self.final_dir.as_path()
    }

    /// Chốt giao dịch: đổi tên thư mục `.partial` thành thư mục Bundle chính thức và tắt cờ xóa của `Drop`.
    ///
    /// Nhận `mut self` theo kiểu tiêu thụ (move) để không thể tái sử dụng `guard` sau khi commit.
    ///
    /// # Errors
    /// Trả về `FsError::Io` nếu thao tác đổi tên thư mục thất bại.
    pub fn commit(mut self) -> Result<PathBuf, FsError> {
        let mut target = self.final_dir.clone();

        if target.exists() {
            if let (Some(parent), Some(base_name)) = (
                self.final_dir.parent(),
                self.final_dir.file_name().and_then(|name| name.to_str()),
            ) {
                for suffix in 2u32.. {
                    let candidate = parent.join(format!("{base_name}-{suffix}"));
                    if !candidate.exists() {
                        target = candidate;
                        break;
                    }
                }
            }
        }

        crate::atomic::atomic_rename_file(&self.partial_dir, &target)?;
        self.committed = true;
        Ok(target)
    }
}

impl Drop for StagingBundleGuard {
    fn drop(&mut self) {
        if !self.committed && self.partial_dir.exists() {
            let _ = std::fs::remove_dir_all(&self.partial_dir);
        }
    }
}

/// Bộ cấp phát đường dẫn con `{category}/{stable|lazer}/<safe_name>` chống đè file trùng tên (`FR-03`).
#[derive(Debug, Default)]
pub struct BundlePathAllocator {
    allocated_lower: HashSet<String>,
}

impl BundlePathAllocator {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Cấp phát `(absolute_dest_path, manifest_relative_path)` an toàn, chuẩn hóa dấu `/` cho `manifest.bbak`,
    /// và tự gắn hậu tố ` (2)`, ` (3)` nếu trùng tên không phân biệt hoa/thường trong cùng thư mục nguồn.
    ///
    /// # Errors
    /// Trả về `FsError` nếu đường dẫn con không vượt qua kiểm tra bảo mật `resolve_safe_child_path`.
    pub fn allocate(
        &mut self,
        bundle_root: &Path,
        category: BundleAssetCategory,
        source: ClientSourceType,
        raw_filename: &str,
    ) -> Result<(PathBuf, String), FsError> {
        let source_dir = match source {
            ClientSourceType::Stable => "stable",
            ClientSourceType::Lazer => "lazer",
            ClientSourceType::Hybrid => "hybrid",
        };

        // Gỡ bỏ tiền tố leo thư mục (`../`, `..\`) trước khi sanitize để giữ nguyên tên file gốc
        // và vẫn áp dụng kiểm tra tên thiết bị Windows (`CON`, `NUL`, ...).
        let mut trimmed_raw = raw_filename.trim();
        while let Some(rest) = trimmed_raw
            .strip_prefix("../")
            .or_else(|| trimmed_raw.strip_prefix("..\\"))
        {
            trimmed_raw = rest;
        }

        let mut safe_name = crate::path_guards::sanitize_archive_filename(trimmed_raw);
        while safe_name.contains("..") {
            safe_name = safe_name.replace("..", "_");
        }

        let (stem, ext) = match safe_name.rfind('.') {
            Some(dot_idx) if dot_idx > 0 => (&safe_name[..dot_idx], &safe_name[dot_idx..]),
            _ => (safe_name.as_str(), ""),
        };

        let prefix = format!("{}/{source_dir}", category.as_dir_name());
        let mut manifest_rel = format!("{prefix}/{safe_name}");

        if self.allocated_lower.contains(&manifest_rel.to_lowercase()) {
            for suffix in 2u32.. {
                let candidate = format!("{prefix}/{stem} ({suffix}){ext}");
                if !self.allocated_lower.contains(&candidate.to_lowercase()) {
                    manifest_rel = candidate;
                    break;
                }
            }
        }

        let abs_path = crate::path_guards::resolve_safe_child_path(bundle_root, &manifest_rel)?;
        self.allocated_lower.insert(manifest_rel.to_lowercase());
        Ok((abs_path, manifest_rel))
    }
}
