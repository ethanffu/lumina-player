# Lumina Player 移动端适配 T3 规格（`lumina-core`）

- 任务：Keel Item 107 T3（移动路径/临时目录/外部工具能力收口 + Android `fontdb` 字体回落）。
- 基准代码：`main` `32a2e25`（已合入 PR #74 `crates/lumina-mobile-core` 与 PR #77 T2 能力协商 `BackendFeature`/`PlaybackCapabilities`/`SpeedRange`/`PlaybackEvent::CapabilitiesChanged`/`CoreError::UnsupportedFeature` 等；PR #82 的 `lumina-mobile-core` workspace 接线在本文基准分支尚未合入，不影响本规格中的 `lumina-core` 路径与符号）。
- 本文件只做设计与可执行代码片段，**不直接修改 `lumina-core`**。实现、编译、测试由 Compass 在 `crates/lumina-core/**` 完成。

---

## 1. 范围与所有权

| 角色 | 可写路径 | 本文对应工作 |
| --- | --- | --- |
| Compass | `crates/lumina-core/**`、根 `Cargo.toml`/`Cargo.lock`、现有共享 crate 合同 | 实现第 2、3、4 节的全部 `lumina-core` 改动；本次无需新增依赖或修改根 manifest/Cargo.lock |
| Keel | `crates/lumina-mobile-core/**`（包括本规格与移动 FFI 合同） | 只提交规格；后续 T4/T5 在移动 crate 内消费 `AppPaths`/`PlatformCapabilities` 与 `MobileError` 映射 |
| Lantern | `ohos/**`、`crates/lumina-ohos-bridge/**`、`crates/lumina-backend-ohos/**` | 在 Compass 落 `init_app_paths` 后，将 OHOS bridge 的 `std::env::set_var` 迁移为显式路径注入（第 2.6 节） |
| Skiff | `crates/lumina-android-bridge/**`、`crates/lumina-backend-android/**` | 参照 Lantern 跟进 Android bridge 的 `std::env::set_var` 迁移（当前 `crates/lumina-android-bridge/src/lib.rs:184-187` 同样注入 env） |
| Beacon | 共享文档 `docs/**`、`.github/workflows/**` | 更新第 5.2 节列出的文档；无需为本任务改 CI 工作流逻辑 |

**Compass 精确写入路径（全部必需/可选改动）**

必需：

- `crates/lumina-core/src/platform_capabilities.rs`（新文件）
- `crates/lumina-core/src/config.rs`
- `crates/lumina-core/src/export.rs`
- `crates/lumina-core/src/stream.rs`
- `crates/lumina-core/src/subtitles/extraction.rs`
- `crates/lumina-core/src/contact_sheet_text.rs`
- `crates/lumina-core/src/lyrics_online.rs`（`lyrics_cache_dir` 改用 `cache_dir()`）
- `crates/lumina-core/src/lib.rs`

不修改（但需确认不受影响）：

- 根 `Cargo.toml`、`Cargo.lock`：不新增依赖，`directories`/`parking_lot` 等现有依赖已足够。
- `crates/lumina-core/src/backend.rs`、`state/controller.rs`、`state/snapshot.rs`：T2 能力类型保持原样；外部工具能力**不**并入 `BackendFeature`/`PlaybackCapabilities`（理由见第 3.1 节）。
- `crates/lumina-core/src/storage.rs`、`sub_search.rs`：`data_dir()` 语义保持签名，自动继承 `AppPaths`；`sub_search::subtitle_download_dir` 仍落到 `data_dir/subtitles`。
- `crates/lumina-core/src/process.rs`：`platform_helper_dirs()` 目前仅 macOS 有额外目录，无需改动；不要在新增代码中写裸 `#[cfg(target_os = "linux")]`。

后续 UI 跟进（Compass 所有，可与本任务同 PR 或另开，非阻塞）：

- `crates/lumina-ui/src/modals/export_clip.rs`、`settings.rs`、`dialogs.rs`、`crates/lumina-ui/src/player/actions.rs`、`probe_queue.rs`、`i18n.rs`：按 `platform_capabilities()` 禁用/隐藏外部工具入口并补中英文 i18n 文案（见第 3.5 节）。

---

## 2. `AppPaths` 与显式路径注入

### 2.1 当前问题（源码已验证）

`crates/lumina-core/src/config.rs`：

- 第 52-55 行：仅定义 `ENV_CONFIG_DIR = "LUMINA_CONFIG_DIR"`、`ENV_DATA_DIR = "LUMINA_DATA_DIR"`。
- 第 58-65 行 `config_dir()`、第 68-75 行 `data_dir()`：只读环境变量，否则 `directories::BaseDirs::new()`；失败回落 `PathBuf::from(".").join(APP_DIR_NAME)`（相对当前工作目录的 `./lumina-player`，在移动进程不可靠/不可写）。
- 第 78-85 行 `config_file_path()` / `database_file_path()`、第 88-105 行 `artwork_cache_dir()` / `thumb_cache_dir()` / `extracted_subtitle_cache_dir()` / `shaders_dir()` 全部派生自 `config_dir()`/`data_dir()`。
- 第 885-892 行 `default_screenshot_dir()`、第 1112-1116 行 `default_export_dir()` 先查 `UserDirs`，失败回落 `data_dir()`。
- 第 1660-1662 行 `Config::load()` 与第 1698-1700 行 `Config::save()` 使用 `config_file_path()`。
- `crates/lumina-core/src/export.rs:1011` 与 `crates/lumina-core/src/stream.rs:365` 直接使用 `std::env::temp_dir()`，没有注入点。
- `crates/lumina-core/src/lyrics_online.rs:374-376` 的 `lyrics_cache_dir()` 用 `data_dir().join("lyrics-cache")`；`crates/lumina-core/src/sub_search.rs:583` 的下载字幕默认目录用 `data_dir().join("subtitles")`。

移动端影响：Android 上 `directories 6` 走 Linux `lin.rs`（读 `$HOME`/XDG），不是应用沙箱目录；iOS 走 `mac.rs` 得到 `Library/Application Support`，缺少独立的 `Library/Caches` 缓存目录；`BaseDirs::new()` 失败时写入相对路径 `./lumina-player`。现有 OHOS bridge 在 `crates/lumina-ohos-bridge/src/lib.rs:191-194` 用 `std::env::set_var` 规避，是进程全局状态（Rust 2024 为 `unsafe`）且不利于多实例/测试隔离。

### 2.2 `AppPaths` 类型与 `OnceLock` 初始化语义

在 `crates/lumina-core/src/config.rs` 顶部增加 `use std::sync::OnceLock;`，并在常量后加入：

```rust
/// Explicit application directories injected by a mobile host shell (FFI).
///
/// All four paths must be non-empty absolute paths. Directories are not
/// created by [`init_app_paths`]; consumers create them lazily when writing
/// config/database/cache/temp files. Injected paths take precedence over the
/// `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR` environment variables and platform
/// `directories` resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub temp_dir: PathBuf,
}

impl AppPaths {
    pub fn new(
        config_dir: impl Into<PathBuf>,
        data_dir: impl Into<PathBuf>,
        cache_dir: impl Into<PathBuf>,
        temp_dir: impl Into<PathBuf>,
    ) -> Self {
        Self {
            config_dir: config_dir.into(),
            data_dir: data_dir.into(),
            cache_dir: cache_dir.into(),
            temp_dir: temp_dir.into(),
        }
    }

    /// Validate non-empty absolute directories. Does not touch the filesystem.
    pub fn validate(&self) -> Result<(), CoreError> {
        for (label, path) in [
            ("config_dir", &self.config_dir),
            ("data_dir", &self.data_dir),
            ("cache_dir", &self.cache_dir),
            ("temp_dir", &self.temp_dir),
        ] {
            if path.as_os_str().is_empty() {
                return Err(CoreError::InvalidInput(format!(
                    "app paths: {label} must not be empty"
                )));
            }
            if !path.is_absolute() {
                return Err(CoreError::InvalidInput(format!(
                    "app paths: {label} must be absolute: {}",
                    path.display()
                )));
            }
        }
        Ok(())
    }
}

static APP_PATHS: OnceLock<AppPaths> = OnceLock::new();

/// Install process-wide explicit application paths.
///
/// Thread-safe via `OnceLock`: the first successful call wins. Repeating the
/// call with identical paths is idempotent (`Ok(())`); a conflicting call
/// returns `CoreError::Config` (FFI can map this to
/// `MobileError::AlreadyInitialized`). Invalid empty/relative paths return
/// `CoreError::InvalidInput` without installing anything.
pub fn init_app_paths(paths: AppPaths) -> Result<(), CoreError> {
    paths.validate()?;
    if let Some(existing) = APP_PATHS.get() {
        return if *existing == paths {
            Ok(())
        } else {
            Err(CoreError::Config(
                "app paths are already initialized with different directories".to_string(),
            ))
        };
    }
    match APP_PATHS.set(paths) {
        Ok(()) => Ok(()),
        Err(paths) => {
            if APP_PATHS.get() == Some(&paths) {
                Ok(())
            } else {
                Err(CoreError::Config(
                    "app paths are already initialized with different directories".to_string(),
                ))
            }
        }
    }
}

/// Injected application paths, if [`init_app_paths`] succeeded in this process.
pub fn app_paths() -> Option<&'static AppPaths> {
    APP_PATHS.get()
}
```

行为约定：

1. **优先级**：`AppPaths` 注入 > 现有 `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR` 环境变量（非空值） > `directories::BaseDirs` 平台目录。
2. **缺失目录**：`init_app_paths` 不执行 `create_dir_all`，也不要求目录预先存在；缺失目录在写入时按现有逻辑懒创建（`Config::save_to`、`LibraryDb::open`、各缓存目录等）。若目录路径被已有普通文件占用，由具体写入操作返回其既有 `CoreError::Io`/`CoreError::Config`。
3. **非法路径**：注入路径为空或相对路径时 `validate()` 返回 `CoreError::InvalidInput`，`OnceLock` 保持未初始化。桌面既有 `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR` 环境变量仍允许相对路径，保持旧行为不被破坏。
4. **无 `BaseDirs` 回落**：删除 `PathBuf::from(".").join(APP_DIR_NAME)` 相对回落。
   - 新增可失败解析 API `try_config_dir()`/`try_data_dir()`/`try_cache_dir()`，在未注入、无有效 env、`BaseDirs::new()` 也失败时返回 `CoreError::Config` 明确错误，供 FFI/移动调用方检查。
   - 兼容旧签名的 `config_dir()`/`data_dir()`/`cache_dir()` 保持 `PathBuf` 返回，但在解析失败时不再返回相对路径，而是 `tracing::warn!` 后回落绝对路径 `std::env::temp_dir().join(APP_DIR_NAME)`。这样现有 `lumina-ui`/`lumina-app` 调用点无需改签名，桌面正常环境行为完全不变。

### 2.3 路径解析函数（替换 `config.rs:57-105`）

将 `config.rs:57-105` 替换为以下实现（保留所有公开函数名）：

```rust
fn resolve_dir(
    injected: Option<&Path>,
    env_value: Option<std::ffi::OsString>,
    platform_dir: Option<PathBuf>,
) -> Option<PathBuf> {
    if let Some(path) = injected {
        return Some(path.to_path_buf());
    }
    if let Some(dir) = env_value.filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    platform_dir
}

fn missing_dir_error(kind: &str, env_name: &str) -> CoreError {
    CoreError::Config(format!(
        "failed to resolve {kind} directory: no AppPaths injected, {env_name} is unset/empty and platform base directories are unavailable"
    ))
}

/// Directory holding `config.toml`; returns an explicit error when no
/// injected path, environment override or platform base directory exists.
pub fn try_config_dir() -> Result<PathBuf, CoreError> {
    resolve_dir(
        APP_PATHS.get().map(|paths| paths.config_dir.as_path()),
        std::env::var_os(ENV_CONFIG_DIR),
        BaseDirs::new().map(|dirs| dirs.config_dir().join(APP_DIR_NAME)),
    )
    .ok_or_else(|| missing_dir_error("config", ENV_CONFIG_DIR))
}

/// Directory holding `library.db`; explicit-error variant of [`data_dir`].
pub fn try_data_dir() -> Result<PathBuf, CoreError> {
    resolve_dir(
        APP_PATHS.get().map(|paths| paths.data_dir.as_path()),
        std::env::var_os(ENV_DATA_DIR),
        BaseDirs::new().map(|dirs| dirs.data_dir().join(APP_DIR_NAME)),
    )
    .ok_or_else(|| missing_dir_error("data", ENV_DATA_DIR))
}

/// Directory holding `config.toml`.
///
/// Precedence: injected [`AppPaths`] > `LUMINA_CONFIG_DIR` > platform config
/// directory. On resolution failure logs a warning and returns an absolute
/// fallback under the OS temp directory instead of the old relative
/// `./lumina-player` path.
pub fn config_dir() -> PathBuf {
    try_config_dir().unwrap_or_else(|err| {
        tracing::warn!(%err, "falling back to absolute temporary app directory for config");
        std::env::temp_dir().join(APP_DIR_NAME)
    })
}

/// Directory holding `library.db` and non-cache application data.
pub fn data_dir() -> PathBuf {
    try_data_dir().unwrap_or_else(|err| {
        tracing::warn!(%err, "falling back to absolute temporary app directory for data");
        std::env::temp_dir().join(APP_DIR_NAME)
    })
}

/// Directory holding derived caches (artwork, thumbnails, extracted
/// subtitles, fetched lyrics).
///
/// Injected `AppPaths::cache_dir` wins (for example iOS `Library/Caches`);
/// without injection this stays [`data_dir`] so existing desktop cache
/// locations are unchanged.
pub fn cache_dir() -> PathBuf {
    match APP_PATHS.get() {
        Some(paths) => paths.cache_dir.clone(),
        None => data_dir(),
    }
}

/// Explicit-error variant of [`cache_dir`].
pub fn try_cache_dir() -> Result<PathBuf, CoreError> {
    match APP_PATHS.get() {
        Some(paths) => Ok(paths.cache_dir.clone()),
        None => try_data_dir(),
    }
}

/// Directory for temporary scratch files (injected `AppPaths::temp_dir` wins,
/// otherwise `std::env::temp_dir()` preserving desktop behavior).
pub fn temp_dir() -> PathBuf {
    APP_PATHS
        .get()
        .map(|paths| paths.temp_dir.clone())
        .unwrap_or_else(std::env::temp_dir)
}

/// Full path to the TOML configuration file.
pub fn config_file_path() -> PathBuf {
    config_dir().join(CONFIG_FILE_NAME)
}

/// Full path to the SQLite library database.
pub fn database_file_path() -> PathBuf {
    data_dir().join(DATABASE_FILE_NAME)
}

/// Directory holding cached embedded album artwork for MPRIS2.
pub fn artwork_cache_dir() -> PathBuf {
    cache_dir().join("artwork-cache")
}

/// Directory holding cached library poster / cover thumbnails.
pub fn thumb_cache_dir() -> PathBuf {
    cache_dir().join("thumb-cache")
}

/// Directory holding extracted embedded subtitle `.srt` cache files.
pub fn extracted_subtitle_cache_dir() -> PathBuf {
    cache_dir().join("subtitles").join("extracted")
}

/// Directory holding user GLSL shaders and shader hooks.
pub fn shaders_dir() -> PathBuf {
    config_dir().join("shaders")
}
```

`config.rs` 其余受影响位置：

1. `default_screenshot_dir()`（第 885-892 行）在注入 `AppPaths` 时跳过 `UserDirs`，直接使用沙箱 `data_dir/screenshots`；桌面未注入行为不变：

```rust
pub fn default_screenshot_dir() -> PathBuf {
    if let Some(paths) = app_paths() {
        return paths.data_dir.join("screenshots");
    }
    UserDirs::new()
        .and_then(|dirs| {
            dirs.picture_dir()
                .map(|pictures| pictures.join("Lumina Player"))
        })
        .unwrap_or_else(|| data_dir().join("screenshots"))
}
```

2. `default_export_dir()`（第 1112-1116 行）同理：

```rust
pub fn default_export_dir() -> PathBuf {
    if let Some(paths) = app_paths() {
        return paths.data_dir.join("exports");
    }
    UserDirs::new()
        .and_then(|dirs| dirs.video_dir().map(|videos| videos.join("Lumina Player")))
        .unwrap_or_else(|| data_dir().join("exports"))
}
```

3. `Config::load()`/`Config::save()`（第 1660-1662、1698-1700 行）无需改签名：仍通过 `config_file_path()` 读取，自动使用注入路径；`Config::load_from`/`save_to` 对显式路径行为不变，配置文件 schema 与 `LUMINA_*` 兼容性保持不变。
4. `cache_audio_artwork()`（第 264-266 行）经 `artwork_cache_dir()` 自动改用 `cache_dir()`。
5. `crates/lumina-core/src/lyrics_online.rs:373-376` 改为：

```rust
pub fn lyrics_cache_dir() -> PathBuf {
    crate::config::cache_dir().join("lyrics-cache")
}
```

`crates/lumina-core/src/sub_search.rs:583` 的 `subtitle_download_dir` 仍使用 `crate::config::data_dir().join("subtitles")`（下载字幕属于应用数据，注入后落在 `AppPaths::data_dir` 下）。

### 2.4 临时目录调用点（`export.rs` / `stream.rs`）

1. `crates/lumina-core/src/export.rs:998-1015` 的 `extract_embedded_subtitle_for_export_with_format`：把第 1011 行 `&std::env::temp_dir()` 改为注入的临时目录，并先确保目录存在（`ExportError` 已有 `Io(#[from] std::io::Error)`）：

```rust
pub fn extract_embedded_subtitle_for_export_with_format(
    ffmpeg: &Path,
    input: &Path,
    stream_ordinal: usize,
    format: EmbeddedSubtitleFormat,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<ExtractedExportSubtitle, ExportError> {
    let temp_dir = crate::config::temp_dir();
    std::fs::create_dir_all(&temp_dir)?;
    extract_embedded_subtitle_for_export_in(
        ffmpeg,
        input,
        stream_ordinal,
        format,
        &temp_dir,
        timeout,
        cancel,
    )
}
```

`extract_embedded_subtitle_for_export_in`（第 1017 行起）签名保留 `temp_dir: &Path`，现有测试继续直接传临时目录。

2. `crates/lumina-core/src/stream.rs:358-379` 的 `YtdlConfigFile::prepare`：把第 365 行 `std::env::temp_dir()` 改为 `crate::config::temp_dir()`，并在循环前创建目录：

```rust
pub fn prepare(network: &NetworkConfig) -> Result<Option<Self>, String> {
    let content = build_ytdl_headers_config(network);
    if content.trim().is_empty() {
        return Ok(None);
    }
    let temp_dir = crate::config::temp_dir();
    std::fs::create_dir_all(&temp_dir)
        .map_err(|err| format!("failed to create temp directory {}: {err}", temp_dir.display()))?;
    for _ in 0..YTDL_CONFIG_CREATE_ATTEMPTS {
        let unique = YTDL_CONFIG_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = temp_dir.join(format!(
            "lumina-ytdl-config-{}-{unique}.conf",
            std::process::id()
        ));
        match Self::create_with_writer(&path, |file| {
            use std::io::Write as _;
            file.write_all(content.as_bytes())
        }) {
            Ok(config) => return Ok(Some(config)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(format!("failed to write yt-dlp config file: {err}")),
        }
    }
    Err("failed to allocate yt-dlp config file".to_string())
}
```

3. `crates/lumina-core/src/export.rs:1313-1325` 的 `temporary_output` 已使用输出文件同目录 `tempfile_in(parent)`，属于导出原子发布语义，**不改**为全局 temp dir；`crates/lumina-core/src/subtitles/extraction.rs:225-228` 使用调用方传入 `cache_dir`，属于缓存目录同盘原子重命名，也保持不变。唯一显式全局临时目录点是 `export.rs:1011` 与 `stream.rs:365`。

### 2.5 `lib.rs` 重导出

在 `crates/lumina-core/src/lib.rs:63-72` 的 `pub use config::{...}` 列表中追加：

```rust
AppPaths, app_paths, cache_dir, init_app_paths, temp_dir, try_cache_dir, try_config_dir,
try_data_dir,
```

保留现有所有导出（`config_file_path`, `data_dir`, `artwork_cache_dir`, `thumb_cache_dir`, `extracted_subtitle_cache_dir`, `shaders_dir`, `default_screenshot_dir`, `default_export_dir` 等）。第 15-38 行的模块声明新增 `pub mod platform_capabilities;`（第 3 节）。

### 2.6 桌面兼容与 OHOS bridge 迁移

- **桌面**：不调用 `init_app_paths` 时路径解析顺序与现行为一致（`LUMINA_*` > `directories`；缓存仍在 `data_dir` 下；`temp_dir` 仍为 `std::env::temp_dir()`）。唯一行为变化是 `BaseDirs::new()` 失败的极端环境从相对 `./lumina-player` 改为绝对 `<temp>/lumina-player` 并记录 warning，不再写当前工作目录。
- **旧 OHOS bridge**：`crates/lumina-ohos-bridge/src/lib.rs:191-194` 仍会 `set_var(LUMINA_CONFIG_DIR, ...)`/`set_var(LUMINA_DATA_DIR, ...)`；由于环境变量优先级仍保留且高于 `BaseDirs`，未迁移的旧 bridge 继续可用，不需要 Compass 改 OHOS crate。
- **Lantern 后续迁移建议**（不阻塞 Compass 本任务）：在 `lumina-ohos-bridge/src/lib.rs::init_inner`（第 147 行起）将 `set_var` 替换为 `lumina_core::init_app_paths(...)`；现有 `InitOptions` 只有 `dataDir`/`configDir`，可先由 `data_dir` 派生子目录保持 wire 兼容，后续再扩展可选 `cacheDir`/`tempDir`（`#[serde(default)]`/`Option<String>` additive）：

```rust
// Lantern 在 crates/lumina-ohos-bridge/src/lib.rs 实现（示意，当前不可由 Keel 写）
let cache_dir = data_dir.join("cache");
let temp_dir = cache_dir.join("tmp");
lumina_core::init_app_paths(lumina_core::AppPaths::new(
    &config_dir,
    &data_dir,
    &cache_dir,
    &temp_dir,
))
.map_err(|err| Error::from_reason(format!("core: {err}")))?;
```

同时删除 `use lumina_core::config::{ENV_CONFIG_DIR, ENV_DATA_DIR};` 和 `unsafe { std::env::set_var(...) }` 块（第 23、191-194 行）。跳过 `init_app_paths` 直接重复调用时，`init_inner` 已有相同目录幂等检查；若目录参数冲突会返回 `AlreadyInitialized` 语义错误。Android bridge `crates/lumina-android-bridge/src/lib.rs:184-187` 可照此由 Skiff 跟进。

### 2.7 `AppPaths` 单元测试（放 `config.rs` 测试模块）

为避免并行测试竞争进程全局 `OnceLock`/环境变量，把优先级逻辑抽成纯函数 `resolve_dir`（已在上方），测试直接覆盖 `resolve_dir` 与 `AppPaths::validate`：

```rust
#[test]
fn app_paths_validation_rejects_empty_and_relative_paths() {
    let valid = AppPaths::new("/a/config", "/a/data", "/a/cache", "/a/tmp");
    assert!(valid.validate().is_ok());

    for bad in [
        AppPaths::new("", "/a/data", "/a/cache", "/a/tmp"),
        AppPaths::new("/a/config", "data", "/a/cache", "/a/tmp"),
        AppPaths::new("/a/config", "/a/data", "", "/a/tmp"),
        AppPaths::new("/a/config", "/a/data", "/a/cache", "tmp"),
        AppPaths::new("relative/config", "/a/data", "/a/cache", "/a/tmp"),
    ] {
        assert!(matches!(bad.validate(), Err(CoreError::InvalidInput(_))));
    }
}

#[test]
fn path_precedence_is_injected_then_env_then_platform() {
    use std::ffi::OsString;
    use std::path::Path;

    let injected = Path::new("/injected");
    let env = Some(OsString::from("/env"));
    let platform = Some(PathBuf::from("/platform"));
    assert_eq!(
        resolve_dir(Some(injected), env.clone(), platform.clone()),
        Some(PathBuf::from("/injected"))
    );
    assert_eq!(
        resolve_dir(None, env.clone(), platform.clone()),
        Some(PathBuf::from("/env"))
    );
    // Empty env override is ignored, matching existing `.filter(|v| !v.is_empty())`.
    assert_eq!(
        resolve_dir(None, Some(OsString::new()), platform.clone()),
        Some(PathBuf::from("/platform"))
    );
    assert_eq!(resolve_dir(None, None, platform), Some(PathBuf::from("/platform")));
    assert_eq!(resolve_dir(None, None, None), None);
}

#[test]
fn missing_platform_dirs_produce_explicit_config_error() {
    // missing_dir_error 是纯函数；验证错误文本包含环境变量名且可映射到 FFI。
    let err = missing_dir_error("config", ENV_CONFIG_DIR);
    assert!(matches!(err, CoreError::Config(_)));
    assert!(err.to_string().contains(ENV_CONFIG_DIR));
}

#[test]
fn temp_dir_fallback_is_never_the_old_relative_path() {
    // 在没有 AppPaths 注入的普通进程/测试进程中 temp_dir 是绝对路径。
    let dir = temp_dir();
    assert!(dir.is_absolute());
    assert_eq!(dir, std::env::temp_dir());
}

#[test]
fn cache_dir_without_injection_preserves_data_dir_layout() {
    let data = data_dir();
    assert_eq!(cache_dir(), data);
    assert_eq!(artwork_cache_dir(), data.join("artwork-cache"));
    assert_eq!(thumb_cache_dir(), data.join("thumb-cache"));
    assert_eq!(
        extracted_subtitle_cache_dir(),
        data.join("subtitles").join("extracted")
    );
}
```

注意：`init_app_paths`/`app_paths` 的 OnceLock 幂等与冲突路径测试建议放在单独集成测试二进制（`crates/lumina-core/tests/app_paths.rs`，独立进程，只让一个测试函数调用 `init_app_paths` 并断言同参 `Ok`、异参 `Err(CoreError::Config)`、`app_paths()` 返回注入值），避免并行单元测试互相影响。环境变量覆盖测试若需构造真实环境，也放该集成测试并使用一次性进程/串行互斥，否则只测 `resolve_dir` 纯函数。

---

## 3. 外部 `ffmpeg` / `yt-dlp` 能力门控

### 3.1 方案决策：独立 `PlatformCapabilities`，不扩展 `PlaybackCapabilities`/`BackendFeature`

**结论：在 `lumina-core` 新增独立模块 `crates/lumina-core/src/platform_capabilities.rs`，定义 `PlatformCapabilities { external_ffmpeg, external_ytdlp }`，不修改已合并的 T2 `BackendFeature`/`PlaybackCapabilities`。**

理由：

1. T2 的 `PlaybackCapabilities`/`BackendFeature`（`crates/lumina-core/src/backend.rs:344-663`）是**每个 `PlaybackBackend`** 的播放命令/事件/源能力：`desktop_full` 固定返回 `BackendFeature::ALL`（39 个，`backend.rs:393-433`），并通过 `PlaybackCommand::required_feature()`（`backend.rs:615-663`）与 `PlaybackCapabilities::supports_command()`（`backend.rs:566-595`）在控制器 `send_command`（`state/controller.rs:335-374`）预检查。外部 `ffmpeg`/`yt-dlp` 是**应用级宿主工具**（导出、内嵌字幕提取、播放列表解析、探测），不是 `PlaybackCommand`，也不归 libmpv/AVPlayer/Media3 任一后端所有。
2. 若把 `ExternalFfmpeg`/`ExternalYtdlp` 加进 `BackendFeature`：`BackendFeature::ALL` 长度和所有桌面 `desktop_full` 断言会变；`MpvBackend` 等不覆写 `capabilities()` 的后端会虚假获得“外部工具能力”；OHOS/Android 能力投影（`crates/lumina-backend-ohos/src/backend.rs:160,713`、`crates/lumina-backend-android/src/backend.rs:161,714`）与桥接 JSON 需要同步理解新位；`CapabilitiesChanged`/`PlaybackCapabilities` 的语义也会被污染。
3. 独立 `PlatformCapabilities` 可按目标编译期给默认值（Android/iOS/OHOS 关闭、桌面开启），支持 `OnceLock` 宿主注入和纯函数测试注入，且不改 `PlaybackBackend` trait、`PlayerSnapshot`、现有 T2 测试和模型。
4. 后续若出现“原生探测/原生导出”能力，可在 `PlatformCapabilities` 增量加字段（`#[serde(default)]`），不影响 `BackendFeature` 的 39 个播放能力位。

### 3.2 新文件 `crates/lumina-core/src/platform_capabilities.rs`

```rust
//! Platform-level host tooling capabilities (external CLI helpers).
//!
//! These bits are deliberately separate from `backend::PlaybackCapabilities`
//! (`BackendFeature`): they gate app-level process-wide helpers (`ffmpeg`,
//! `yt-dlp`) used by export, embedded subtitle extraction, playlist
//! resolution and video probing, not commands handled by a playback backend.
//!
//! Mobile sandboxes (Android/iOS) cannot spawn bundled external executables,
//! and OHOS reports `target_os = "linux", target_env = "ohos"`; all three
//! default to disabled at compile time. Desktop targets keep both enabled.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::backend::CoreError;

/// Compile-time default for external helper availability.
///
/// Explicitly excludes OHOS (`target_os = "linux"` + `target_env = "ohos"`)
/// because the Linux `target_os` predicate alone matches OHOS too.
pub const fn default_external_tools_enabled() -> bool {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        false
    } else if cfg!(all(target_os = "linux", target_env = "ohos")) {
        false
    } else {
        true
    }
}

/// Process-wide availability bits for optional external command-line tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub struct PlatformCapabilities {
    /// External `ffmpeg` executable may be discovered and spawned.
    pub external_ffmpeg: bool,
    /// External `yt-dlp`/`youtube-dl` executable may be discovered and spawned.
    pub external_ytdlp: bool,
}

impl PlatformCapabilities {
    /// Compile-time platform default (desktop enabled; Android/iOS/OHOS disabled).
    pub const fn platform_default() -> Self {
        Self {
            external_ffmpeg: default_external_tools_enabled(),
            external_ytdlp: default_external_tools_enabled(),
        }
    }

    /// Explicit override for host shells and tests.
    pub const fn with_external_tools(external_ffmpeg: bool, external_ytdlp: bool) -> Self {
        Self {
            external_ffmpeg,
            external_ytdlp,
        }
    }

    /// Desktop/full capability set (both external tools available).
    pub const fn all_available() -> Self {
        Self::with_external_tools(true, true)
    }

    /// Mobile profile: no external helper processes.
    pub const fn mobile_disabled() -> Self {
        Self::with_external_tools(false, false)
    }
}

impl Default for PlatformCapabilities {
    fn default() -> Self {
        Self::platform_default()
    }
}

static PLATFORM_CAPABILITIES: OnceLock<PlatformCapabilities> = OnceLock::new();

/// Install process-wide capabilities (host FFI init or integration tests).
///
/// Thread-safe via `OnceLock`; identical repeat calls are idempotent and
/// conflicting calls return `CoreError::Config` (FFI maps this to
/// `MobileError::AlreadyInitialized`).
pub fn init_platform_capabilities(capabilities: PlatformCapabilities) -> Result<(), CoreError> {
    if let Some(existing) = PLATFORM_CAPABILITIES.get() {
        return if *existing == capabilities {
            Ok(())
        } else {
            Err(CoreError::Config(
                "platform capabilities are already initialized with different values".to_string(),
            ))
        };
    }
    match PLATFORM_CAPABILITIES.set(capabilities) {
        Ok(()) => Ok(()),
        Err(capabilities) => {
            if PLATFORM_CAPABILITIES.get() == Some(&capabilities) {
                Ok(())
            } else {
                Err(CoreError::Config(
                    "platform capabilities are already initialized with different values"
                        .to_string(),
                ))
            }
        }
    }
}

/// Active capabilities: installed override, otherwise compile-time platform default.
pub fn platform_capabilities() -> PlatformCapabilities {
    PLATFORM_CAPABILITIES
        .get()
        .copied()
        .unwrap_or_else(PlatformCapabilities::platform_default)
}
```

`lib.rs` 第 15-38 行新增 `pub mod platform_capabilities;`，并在导出区追加：

```rust
pub use platform_capabilities::{
    PlatformCapabilities, default_external_tools_enabled, init_platform_capabilities,
    platform_capabilities,
};
```

### 3.3 探测与调用点门控

#### 3.3.1 `export.rs`：`ffmpeg` 探测与导出入口

在 `crates/lumina-core/src/export.rs` 引入 `use crate::platform_capabilities::{PlatformCapabilities, platform_capabilities};`。

替换 `detect_ffmpeg_binary`（第 332-348 行）：

```rust
/// Detect an `ffmpeg` binary: returns `None` immediately when the active
/// [`PlatformCapabilities`] disables external ffmpeg (mobile), before probing
/// configured paths, helper directories or `PATH`.
pub fn detect_ffmpeg_binary(configured: Option<&Path>) -> Option<PathBuf> {
    detect_ffmpeg_binary_with(configured, platform_capabilities())
}

/// Capability-injected variant used by host shells and unit tests.
pub fn detect_ffmpeg_binary_with(
    configured: Option<&Path>,
    capabilities: PlatformCapabilities,
) -> Option<PathBuf> {
    if !capabilities.external_ffmpeg {
        return None;
    }
    let extra_dirs = platform_helper_dirs();
    let path_var = std::env::var_os("PATH");
    let windows = cfg!(windows);
    if let Some(path) = configured.filter(|path| !path.as_os_str().is_empty()) {
        return find_configured_binary(path, &extra_dirs, path_var.as_deref(), windows, false);
    }
    #[cfg(windows)]
    let names: &[&str] = &["ffmpeg", "ffmpeg.exe"];
    #[cfg(not(windows))]
    let names: &[&str] = &["ffmpeg"];
    find_first_binary_in_search_paths(names, &extra_dirs, path_var.as_deref(), windows)
}

fn ensure_ffmpeg_available(capabilities: PlatformCapabilities) -> Result<(), ExportError> {
    if capabilities.external_ffmpeg {
        Ok(())
    } else {
        Err(ExportError::FfmpegNotFound)
    }
}
```

在各公开执行入口顶部加 `ensure_ffmpeg_available(platform_capabilities())?;`，保持签名与现有错误变体 `ExportError::FfmpegNotFound`（第 315-330 行）不变，避免新增枚举变体破坏调用方匹配：

- `extract_embedded_subtitle_for_export_with_format`（第 998-1005 行；`extract_embedded_subtitle_for_export` 委托它，自动覆盖）
- `run_ffmpeg_export_with_progress`（第 1408-1419 行；`run_ffmpeg_export` 委托它，自动覆盖）
- `run_ffmpeg_export_reserved_with_progress`（第 1427-1453 行）
- `run_contact_sheet_export`（第 1765-1786 行）
- `run_contact_sheet_export_reserved`（第 1796-1818 行）

示例（`run_ffmpeg_export_with_progress`）：

```rust
pub fn run_ffmpeg_export_with_progress<F>(
    ffmpeg: &Path,
    request: &ExportRequest,
    timeout: Duration,
    cancel: &AtomicBool,
    progress: F,
) -> Result<(), ExportError>
where
    F: Fn(f32) + Send + Sync + 'static,
{
    ensure_ffmpeg_available(platform_capabilities())?;
    run_ffmpeg_export_inner(ffmpeg, request, timeout, cancel, Box::new(progress), None)
}
```

另外在 `run_command_with_control_progress`（第 1221-1230 行、`Command::new(program)` 前）加最后防线检查：

```rust
if !platform_capabilities().external_ffmpeg {
    return Err(ExportError::FfmpegNotFound);
}
```

`export.rs` 第 330-348 行之外无其他探测函数；`ExportError::FfmpegNotFound` 的既有错误串保留，UI 可继续用 `Key::ExportFfmpegNotFound`（`crates/lumina-ui/src/i18n.rs:945`）。`run_ffmpeg_export` 既有真实脚本测试在 Linux 桌面默认 `PlatformCapabilities::default()` 为 `true`，行为不变。

#### 3.3.2 `subtitles/extraction.rs`：内嵌字幕提取

在 `crates/lumina-core/src/subtitles/extraction.rs:270-285` 增加可测试的能力检查辅助函数并接入 `extract_embedded_subtitle_to_cache`（`core` 现有 `CoreError` 无外部工具变体，使用既有 `InvalidInput` 并给出稳定文案，避免新增变体）：

```rust
fn ensure_ffmpeg_enabled(
    capabilities: crate::platform_capabilities::PlatformCapabilities,
) -> Result<(), CoreError> {
    if capabilities.external_ffmpeg {
        Ok(())
    } else {
        Err(CoreError::InvalidInput(
            "embedded subtitle extraction is unavailable: external ffmpeg is disabled on this platform"
                .to_string(),
        ))
    }
}

pub fn extract_embedded_subtitle_to_cache(
    ffmpeg: &Path,
    media_path: &Path,
    subtitle_stream_ordinal: usize,
    cache_dir: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf, CoreError> {
    ensure_ffmpeg_enabled(crate::platform_capabilities::platform_capabilities())?;
    extract_embedded_subtitle_to_cache_with_timeout(
        ffmpeg,
        media_path,
        subtitle_stream_ordinal,
        cache_dir,
        cancel,
        Duration::from_secs(EMBEDDED_SUBTITLE_EXTRACTION_TIMEOUT_SECS),
    )
}
```

`extract_embedded_subtitle_to_cache_with_timeout`（第 192 行起）与 `run_ffmpeg_extraction`（第 124 行起的 `Command::new(ffmpeg)`）保持不变；桌面默认能力为 true，既有测试（第 287 行起）不受影响。移动端 UI/FFI 应先检查能力禁用入口，直接调用也会得到明确错误而不是 spawn 失败。

#### 3.3.3 `stream.rs`：`yt-dlp` 探测与播放列表解析

替换 `detect_ytdl_binary`（`crates/lumina-core/src/stream.rs:70-89`）：

```rust
pub fn detect_ytdl_binary(configured: Option<&Path>) -> Option<PathBuf> {
    detect_ytdl_binary_with(configured, platform_capabilities())
}

/// Capability-injected variant used by host shells and unit tests.
pub fn detect_ytdl_binary_with(
    configured: Option<&Path>,
    capabilities: PlatformCapabilities,
) -> Option<PathBuf> {
    if !capabilities.external_ytdlp {
        return None;
    }
    let extra_dirs = platform_helper_dirs();
    let path_var = std::env::var_os("PATH");
    let windows = cfg!(windows);
    if let Some(path) = configured.filter(|path| !path.as_os_str().is_empty()) {
        return find_configured_binary(path, &extra_dirs, path_var.as_deref(), windows, true);
    }
    find_first_binary_in_search_paths(
        &["yt-dlp", "youtube-dl"],
        &extra_dirs,
        path_var.as_deref(),
        windows,
    )
}

fn ensure_ytdl_available(capabilities: PlatformCapabilities) -> Result<(), CoreError> {
    if capabilities.external_ytdlp {
        Ok(())
    } else {
        Err(CoreError::InvalidInput(
            "yt-dlp playlist resolution is unavailable: external yt-dlp is disabled on this platform"
                .to_string(),
        ))
    }
}
```

拆分 `resolve_ytdl_playlist`（第 540-573 行）为公开入口 + 可注入测试变体，行为与参数完全兼容：

```rust
/// Resolve a remote playlist URL into items using `yt-dlp --flat-playlist`.
pub fn resolve_ytdl_playlist(
    binary: &Path,
    url: &str,
    config: &NetworkConfig,
) -> Result<Vec<PlaylistItem>, CoreError> {
    resolve_ytdl_playlist_with(binary, url, config, platform_capabilities())
}

fn resolve_ytdl_playlist_with(
    binary: &Path,
    url: &str,
    config: &NetworkConfig,
    capabilities: PlatformCapabilities,
) -> Result<Vec<PlaylistItem>, CoreError> {
    let url = url.trim();
    if url.is_empty() {
        return Err(CoreError::InvalidInput("URL cannot be empty".to_string()));
    }
    ensure_ytdl_available(capabilities)?;
    let config_file = YtdlConfigFile::prepare(config).map_err(CoreError::Backend)?;
    let mut command = Command::new(binary);
    command.args(["--flat-playlist", "--dump-single-json", "--no-warnings"]);
    if let Some(config_file) = config_file.as_ref() {
        command.arg("--config-locations").arg(config_file.path());
    }
    command.arg("--").arg(url);
    let (success, stdout, stderr) = run_command_with_timeout(command, YTDL_TIMEOUT)?;
    if !success {
        let detail = stderr.trim();
        let detail = if detail.chars().count() > 300 {
            let truncated: String = detail.chars().take(300).collect();
            format!("{truncated}…")
        } else {
            detail.to_string()
        };
        return Err(CoreError::Backend(if detail.is_empty() {
            "yt-dlp failed".to_string()
        } else {
            format!("yt-dlp failed: {detail}")
        }));
    }
    parse_ytdl_json(&stdout, url)
}
```

（注意：URL 空校验先于能力校验，保持既有输入错误优先级；也可以在 `ensure_ytdl_available` 后校验，两者均有明确错误，但推荐保留现有空 URL 行为。）

`YtdlConfigFile::prepare`（第 358-379 行）只负责临时文件写入，不被单独门控；`build_ytdl_headers_config`/`build_ytdl_raw_options*`/`parse_ytdl_json` 为纯函数，移动端/测试仍可调用，不受影响。`detect_ytdl_binary` 的既有被调方 `crates/lumina-backend-mpv/src/engine/filters.rs:14,75` 与 UI settings/dialogs 自动得到 `None`。

#### 3.3.4 `config.rs` 与 `video_probe` 消费者

- `crates/lumina-core/src/config.rs` 只保存用户配置的 `ExportConfig::ffmpeg_path`（第 1080 行附近）与 `NetworkConfig::ytdl_path`（第 820 行附近），不直接探测或 spawn 外部工具；本次不需要在 `config.rs` 增加能力字段或改 `config.toml` schema。`ExportConfig::validate()`/`NetworkConfig::validate()` 保持原样（空字符串归一化为 `None`，不检查二进制是否存在）。
- `crates/lumina-backend-mpv/src/video_probe.rs:21,85` 的 `VideoProbeWorker::start` 调用 `lumina_core::detect_ffmpeg_binary(ffmpeg_path.as_deref())`：移动端由于能力关闭返回 `None`，不会 spawn `ffmpeg`；当前实现随后在 `probe_video_request`（第 185 行附近）回落到 headless libmpv（桌面路径）。移动端不使用 `lumina-backend-mpv`，应由移动后端提供原生探测（Keel T4/T5 的 `lumina-mobile-core::media::probe` provider / iOS AVFoundation `AVURLAsset`+`AVAssetTrack` / Android `MediaMetadataRetriever` / OHOS `AVMetadataExtractor`），在 Compass 落 PR #82 接线后直接使用 DTO；本次 `lumina-core` 不引入探测接口变更。
- `lumina-ui/src/player/probe_queue.rs` 仍只生成 `VideoProbeRequest`；UI 后续应在能力关闭且无原生探测 provider 时跳过入队/展示降级（第 3.5 节）。

### 3.4 移动端行为汇总

| 调用点 | 桌面默认（`PlatformCapabilities::platform_default()`） | 移动默认（Android/iOS/OHOS，`external_ffmpeg/ytdlp = false`） |
| --- | --- | --- |
| `detect_ffmpeg_binary(None/Some(path))` | 保持既有配置路径/helper 目录/`PATH` 探测 | 立即 `None`（不访问 `PATH`/configured path） |
| `detect_ytdl_binary(None/Some(path))` | 保持既有探测 | 立即 `None` |
| `run_ffmpeg_export*` / `run_contact_sheet_export*` | 正常执行；缺失 ffmpeg 时 `ExportError::FfmpegNotFound` | 入口直接 `Err(ExportError::FfmpegNotFound)`，不创建输出临时文件、不 spawn |
| `extract_embedded_subtitle_for_export*` | 正常执行 | 入口 `Err(ExportError::FfmpegNotFound)` |
| `extract_embedded_subtitle_to_cache` | 正常执行/缺失 ffmpeg 报既有错误 | `Err(CoreError::InvalidInput("embedded subtitle extraction is unavailable: ..."))` |
| `resolve_ytdl_playlist` | 正常执行 | `Err(CoreError::InvalidInput("yt-dlp playlist resolution is unavailable: ..."))`（空 URL 仍先报 URL 错） |
| `VideoProbeWorker::start`（mpv crate） | ffmpeg 可用则用 ffmpeg，否则 libmpv fallback | `detect_ffmpeg_binary` 为 `None`，无 ffmpeg 子进程；移动端改走原生探测/不启用此 worker |
| UI 导出/字幕/播放列表/设置入口 | 既有 `detect_*` 逻辑不变 | `detect_*` 返回 `None`，入口自然显示未找到；UI 可按第 3.5 节主动禁用 |

### 3.5 UI/FFI 暴露预期

- **FFI/桥接**：`platform_capabilities()` 是纯 `Copy` 且可 `serde` 序列化的记录，T5 的 UniFFI/JSON FFI 直接投影为 `{ external_ffmpeg, external_ytdlp }`（camelCase 由 FFI 层决定，例如 `externalFfmpeg`/`externalYtdlp` additive 字段）。现有 OHOS/Android `capabilities` 响应（`AvPlayerCapabilities`/`ExoPlayerCapabilities`）不要求本任务改 wire 结构；Lantern/Skiff 可选择在 `init`/`health` 响应中新增可选 `platformCapabilities` 字段（additive、带默认），不要删除既有字段。宿主 FFI init 若需要覆盖默认值，调用 `lumina_core::init_platform_capabilities(...)`（对象冲突映射到 `MobileError::AlreadyInitialized`）。
- **UI（Compass 后续）**：在打开导出/联系表弹窗、内嵌字幕提取、yt-dlp 播放列表解析前检查 `lumina_core::platform_capabilities()`，为 `false` 时禁用/隐藏入口并显示能力禁用提示（新增 i18n key 由 Compass 写 `crates/lumina-ui/src/i18n.rs` 的英文与 `简体中文`）。当前即使 UI 未改，`detect_ffmpeg_binary`/`detect_ytdl_binary` 返回 `None` + 导出入口返回 `ExportError::FfmpegNotFound` 也已是优雅降级，不会尝试 spawn。涉及的现有调用点：`lumina-ui/src/modals/settings.rs:168,298,674`（yt-dlp 探测）、`modals/dialogs.rs:1757,2223`（yt-dlp 解析）、`modals/export_clip.rs:720,1068`（ffmpeg 探测/联系表）、`player/actions.rs:876,922`（内嵌字幕提取）、`player/mod.rs:527,729`（probe worker 重启）。

### 3.6 测试（`export.rs` / `stream.rs` / `subtitles/extraction.rs` / 新模块单元测试）

纯函数注入测试不修改全局 `OnceLock`，保证与并行测试隔离：

1. `platform_capabilities::default_external_tools_enabled` 在当前 Linux 桌面测试目标为 `true`；`PlatformCapabilities::default() == platform_default()`；`PlatformCapabilities::mobile_disabled()` 两位均为 `false`；`PlatformCapabilities::all_available()` 两位均为 `true`；serde JSON 缺字段反序列化使用 `Default`（`#[serde(default)]`）得到平台默认值。
2. `detect_ffmpeg_binary_with`:
   - 在临时目录创建可执行假 `ffmpeg` 文件，`detect_ffmpeg_binary_with(Some(&fake), PlatformCapabilities::all_available()) == Some(fake)`；
   - 同一 `fake` 路径传 `PlatformCapabilities::mobile_disabled()` 必须返回 `None`（即使 configured 指向已存在文件）；
   - `detect_ffmpeg_binary_with(None, PlatformCapabilities::mobile_disabled()) == None`。
3. `detect_ytdl_binary_with`: 同上（假 `yt-dlp`/`youtube-dl` 文件；`mobile_disabled()` 返回 `None`；`all_available()` 返回 `Some`）。
4. `ensure_ffmpeg_available(PlatformCapabilities::mobile_disabled())` 返回 `Err(ExportError::FfmpegNotFound)`；`all_available()` 返回 `Ok(())`。`run_ffmpeg_export`/`run_contact_sheet_export` 既有真实/假脚本测试在桌面默认能力下全部保持通过。
5. `ensure_ytdl_available` 同上返回 `Err(CoreError::InvalidInput(_))`/`Ok(())`；`resolve_ytdl_playlist_with` 在 `mobile_disabled()` 下即使传入不存在的脚本或假脚本也不执行（返回能力错误），`all_available()` 保持现有假脚本测试行为。
6. 可选集成测试（`crates/lumina-core/tests/platform_capabilities.rs`，独立进程）：`init_platform_capabilities(PlatformCapabilities::mobile_disabled())` 首次 `Ok`，同值重复 `Ok`，异值 `Err(CoreError::Config(_))`；`platform_capabilities()` 返回注入值；`detect_ffmpeg_binary(None)` 为 `None`。注意该测试进程内不恢复全局状态，因此不要放进会共享进程的其他测试文件。
7. 既有测试回归：`config.rs` 的 `LUMINA_*` 路径/配置读写测试、`export.rs` 假脚本/真实 ffmpeg 测试、`stream.rs` yt-dlp 假脚本测试、`subtitles/extraction.rs` 提取测试均须全绿；若环境无 `ffmpeg`，按既有跳过逻辑报告为跳过而非通过。

`cfg` 谓词注意：新增代码只使用 `default_external_tools_enabled()` 中的 `cfg!(any(target_os = "android", target_os = "ios"))` 与 `cfg!(all(target_os = "linux", target_env = "ohos"))`。**禁止**写 `#[cfg(target_os = "linux")]` 单独判断桌面，因为 OHOS 满足 `target_os = "linux"` 且 `target_env = "ohos"`。桌面/其他平台判定若未来需要，写成 `all(target_os = "linux", not(target_env = "ohos"))`。

---

## 4. Android `fontdb` 字体目录回落

### 4.1 现状（源码已验证）

`crates/lumina-core/src/contact_sheet_text.rs`：

- 第 1-5 行模块文档：懒加载 `fontdb` 系统字体并用 `swash` 栅格化；无可用系统字体时降级 ASCII 5x7 位图字体。
- 第 49 行 `static SYSTEM_FONT_SET: OnceLock<Mutex<FontSet>>`。
- 第 61-66 行 `FontSet::system()` 只执行 `Database::new(); db.load_system_fonts(); Self::from_database(db)`。
- 第 302-316 行 `draw_text` 首次调用时初始化 `FontSet::system()` 并复用。
- 第 318-330 行 `draw_text_with_font_set`：`FontSet::draw_text` 返回 `false`（无可用主字体）时回落到 `draw_bitmap_text`（第 411-446 行既有 ASCII 5x7）。
- `fontdb 0.24.0` 的 `load_system_fonts()` 只有 Windows、macOS/iOS、Linux（显式 `not(target_os = "android")`）分支，**没有 Android 分支**；Android 上当前不会加载任何 `/system/fonts` 字体，联系表标题/标签（含中文）退化为 ASCII 5x7（不 panic，但中文显示为 `?` 样式位图）。

### 4.2 修改 `contact_sheet_text.rs`

在 import 区加入 `use std::path::Path;`（Android 分支需要 `PathBuf` 时用 `std::path::PathBuf` 或按下方代码用 `Vec<&Path>` 避免额外 import）。

用以下辅助逻辑替换第 61-66 行的 `FontSet::system`，并新增可测试辅助函数：

```rust
/// Android has no `fontdb` system-font scanner branch; load the ROM font
/// directories explicitly. Non-Android targets keep `load_system_fonts()`.
fn load_platform_fonts(db: &mut Database) {
    #[cfg(target_os = "android")]
    {
        let dirs: Vec<&Path> = ANDROID_FONT_DIRS.iter().map(Path::new).collect();
        if load_fonts_from_dirs(db, &dirs) == 0 {
            // Future fontdb versions or custom ROM layouts may expose fonts
            // through a system scanner; keep it as a last resort.
            db.load_system_fonts();
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        db.load_system_fonts();
    }
}

#[cfg(any(target_os = "android", test))]
const ANDROID_FONT_DIRS: &[&str] = &[
    "/system/fonts",
    "/product/fonts",
    "/apex/com.android.runtime/fonts",
];

/// Load every existing font directory in order, returning the number of
/// directories scanned. Kept separate from `cfg(target_os = "android")` so
/// host tests can exercise directory filtering/degradation without Android.
#[cfg(any(target_os = "android", test))]
fn load_fonts_from_dirs(db: &mut Database, dirs: &[&Path]) -> usize {
    let mut scanned = 0;
    for dir in dirs {
        if dir.is_dir() {
            db.load_fonts_dir(dir);
            scanned += 1;
        }
    }
    scanned
}
```

`FontSet::system` 改为：

```rust
impl FontSet {
    fn system() -> Self {
        let mut db = Database::new();
        load_platform_fonts(&mut db);
        Self::from_database(db)
    }
    // from_database 及后续逻辑保持不变
}
```

说明：

- `/system/fonts` 是 Android 主系统字体目录；`/product/fonts`（Product 分区）与 `/apex/com.android.runtime/fonts`（APEX 运行时字体，Android 10+ 常见）作为次级目录。`load_fonts_dir` 只读取存在目录；不存在目录不报错。
- `load_fonts_from_dirs` 仅在 Android 或 `cfg(test)` 编译，桌面非测试构建不会产生 `dead_code` 警告。
- 保留 `PREFERRED_FAMILIES`（含 Noto Sans CJK / Source Han / WenQuanYi / PingFang 等）与 `FontSet::from_database` 的排序/回退逻辑不变；若 ROM 无可用字体或全部字体无法解析，`primary_index()` 返回 `None`，`draw_text_with_font_set` 自动回落到既有 ASCII 5x7 位图，不 panic。
- 不需要新依赖；`fontdb::Database::load_fonts_dir` 是 `fontdb 0.24` 已有 API。

### 4.3 测试与局限

在 `contact_sheet_text.rs` 的 `#[cfg(test)] mod tests`（第 504 行起）新增（Linux 主机可运行）：

```rust
#[test]
fn font_dir_loader_skips_missing_dirs_and_degrades_to_bitmap() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing-fonts");
    let mut empty_db = Database::new();
    let scanned = load_fonts_from_dirs(&mut empty_db, &[missing.as_path()]);
    assert_eq!(scanned, 0);

    let mut db = Database::new();
    let scanned = load_fonts_from_dirs(&mut db, &[dir.path()]);
    assert_eq!(scanned, 1);
    let mut font_set = FontSet::from_database(db);
    assert!(font_set.primary_index().is_none());

    let mut rendered = RgbaImage::from_pixel(120, 24, Rgba([12, 15, 22, 255]));
    draw_text_with_font_set(
        &mut rendered,
        2,
        2,
        "中文AB",
        1,
        Rgba([245, 247, 252, 255]),
        &mut font_set,
    );
    let mut expected = RgbaImage::from_pixel(120, 24, Rgba([12, 15, 22, 255]));
    draw_bitmap_text(&mut expected, 2, 2, "??AB", 1, Rgba([245, 247, 252, 255]));
    assert_eq!(rendered.as_raw(), expected.as_raw());
}

#[test]
fn android_font_dir_list_prefers_system_fonts() {
    assert_eq!(ANDROID_FONT_DIRS.first().copied(), Some("/system/fonts"));
    assert!(ANDROID_FONT_DIRS.contains(&"/product/fonts"));
}
```

注意：`tempfile` 已是 `lumina-core` 的 workspace 依赖（用于现有测试与导出），`config.rs` 测试已使用 `tempfile::tempdir()`。

局限：

- Linux 主机只能验证非 Android 路径（`load_platform_fonts` 走 `load_system_fonts`）、目录过滤辅助函数与位图降级；`#[cfg(target_os = "android")]` 分支的真实加载需 Android 设备/模拟器验证。
- `/system/fonts` 的可读性、`fontdb` 对 Android 字体集合（`.ttf`/`.otf`/`.ttc`）的解析、CJK 字形是否命中 `PREFERRED_FAMILIES`、内存映射（`SharedFile`/`memmap2`）行为均未在本机验证。
- OHOS（`target_os = "linux", target_env = "ohos"`）不在此 Android 分支内；若后续 OHOS 联系表需要字体，应另行按 OHOS 字体目录/`fontconfig` 方案评审，不要误用裸 `target_os = "linux"`。

---

## 5. Compass 精确文件清单、验收矩阵、Beacon 文档与风险

### 5.1 Compass 文件清单

| 文件 | 必需改动 |
| --- | --- |
| `crates/lumina-core/src/platform_capabilities.rs`（新增） | `PlatformCapabilities`、`default_external_tools_enabled`、`init_platform_capabilities`、`platform_capabilities` 及单元测试（第 3.2、3.6 节）。 |
| `crates/lumina-core/src/lib.rs` | 第 15-38 行加 `pub mod platform_capabilities;`；第 40-54 行后/第 63-72 行导出 `AppPaths`/`init_app_paths`/`app_paths`/`try_*`/`cache_dir`/`temp_dir` 与 `PlatformCapabilities` 相关符号（第 2.5、3.2 节）；保留既有导出。 |
| `crates/lumina-core/src/config.rs` | 第 12 行附近加 `OnceLock` 导入；第 52-105 行实现 `AppPaths`、`OnceLock`、`resolve_dir`、`try_config_dir`/`try_data_dir`/`try_cache_dir`、`config_dir`/`data_dir`/`cache_dir`/`temp_dir`，并将 cache 派生改走 `cache_dir()`；第 885-892 行 `default_screenshot_dir` 与第 1112-1116 行 `default_export_dir` 注入优先；第 1660/1698 行 `Config::load`/`save` 自动继承；新增 `AppPaths` 纯函数/校验测试（第 2.7 节）。 |
| `crates/lumina-core/src/export.rs` | 第 332-348 行拆 `detect_ffmpeg_binary_with` + 能力门控；新增 `ensure_ffmpeg_available`；第 998-1015 行使用 `temp_dir()` 并 `create_dir_all`；第 1221-1230 行 `run_command_with_control_progress` 能力防线；第 1408、1427、1765、1796 行各公开入口加能力检查；新增探测/门控/导出不 spawn 回归测试。 |
| `crates/lumina-core/src/stream.rs` | 第 70-89 行拆 `detect_ytdl_binary_with` + 能力门控；第 358-379 行 `YtdlConfigFile::prepare` 使用 `temp_dir()` 并 `create_dir_all`；第 540-573 行 `resolve_ytdl_playlist` 拆 `_with` 并加 `ensure_ytdl_available`；新增探测/门控测试。 |
| `crates/lumina-core/src/subtitles/extraction.rs` | 第 270-285 行新增 `ensure_ffmpeg_enabled` 并在 `extract_embedded_subtitle_to_cache` 顶部调用 `external_ffmpeg` 能力检查；新增 `#[cfg(test)]` 单测 `ensure_ffmpeg_enabled(PlatformCapabilities::mobile_disabled())` 返回 `Err(CoreError::InvalidInput(_))`、`all_available()` 返回 `Ok(())`。 |
| `crates/lumina-core/src/contact_sheet_text.rs` | 第 61-66 行 `FontSet::system` 改走 `load_platform_fonts`；新增 `ANDROID_FONT_DIRS`、`load_fonts_from_dirs`、`load_platform_fonts`（第 4.2 节）；第 504 行起测试模块新增字体目录/降级测试。 |
| `crates/lumina-core/src/lyrics_online.rs` | 第 373-376 行 `lyrics_cache_dir()` 改 `crate::config::cache_dir().join("lyrics-cache")`。 |
| `crates/lumina-core/tests/app_paths.rs`（建议新增，可选） | 独立进程验证 `init_app_paths` 幂等/冲突、`app_paths()`、注入优先级（第 2.7 节）。 |
| `crates/lumina-core/tests/platform_capabilities.rs`（建议新增，可选） | 独立进程验证 `init_platform_capabilities` 幂等/冲突与 `detect_*` 返回 `None`（第 3.6 节）。 |

非 Compass 文件（仅列出协调项，Compass 不改）：

- Lantern（OHOS）：`crates/lumina-ohos-bridge/src/lib.rs` 迁移 `set_var` -> `init_app_paths`（第 2.6 节）；可选 `InitOptions` 增加 `cacheDir`/`tempDir` 与 `capabilities` 响应原子段 `platformCapabilities`。
- Skiff（Android bridge）：`crates/lumina-android-bridge/src/lib.rs:184-187` 同样迁移（可复用 Lantern 方案）。
- Beacon：第 5.2 节共享文档。

### 5.2 Beacon 文档更新

1. `docs/OWNERSHIP.md`（`Config, library paths and data compatibility` 段）：记录 `AppPaths`/`init_app_paths` 注入优先级（注入 > `LUMINA_*` > `directories`）、`try_*` 显式错误与不再相对回落、`cache_dir`/`temp_dir` 语义；记录 `PlatformCapabilities` 与 `PlaybackCapabilities` 的边界及移动端默认关闭；记录 Android 联系表字体目录回落；更新 OHOS/Android bridge 后续迁移说明。
2. `docs/ARCHITECTURE.md`：补充移动端路径注入/缓存分层（iOS `Library/Caches`、Android `cacheDir`）、外部工具能力门控（导出/内嵌字幕/yt-dlp/探测降级）和 `contact_sheet_text` 平台字体加载；说明 T2 能力协商与 T3 平台能力的区分。
3. `docs/CONFIGURATION.md`：说明 `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR` 仍兼容但注入路径优先；移动端不依赖外部 `ffmpeg`/`yt-dlp`，相关导出/字幕/播放列表功能优雅禁用；`config.toml` 字段与默认/夹紧行为不变（`config.rs` 文档漂移测试覆盖此文件，勿改坏既有键说明）。
4. `docs/TESTING.md`：补充 `lumina-core` 新单测/集成测试与桌面回归命令；列明 Android/iOS/OHOS 运行时与字体加载为未验证（除非 CI 新增真机/模拟器）。
5. `docs/PARITY.md`（可选）：记录移动端导出的降级与后续原生替代路线（iOS `AVAssetExportSession`/Android Media3 Transformer/内嵌字幕 Rust demuxer）。

### 5.3 验收/测试矩阵

| # | 场景 | 断言/验收点 |
| --- | --- | --- |
| 1 | `AppPaths` 校验 | 空路径、相对路径注入均 `Err(CoreError::InvalidInput)`；四个绝对路径 `Ok`；校验不创建目录。 |
| 2 | 路径优先级 | `resolve_dir` 注入 > 非空 env > 平台目录；空 env 被忽略；全部缺失返回 `None`；`try_config_dir`/`try_data_dir` 返回含 env 名的 `CoreError::Config`。 |
| 3 | 无相对回落 | `config_dir()`/`data_dir()` 在无 env/无注入且模拟平台缺失时（通过纯 helper/fallback 测试）返回绝对临时目录，不再出现 `./lumina-player`；`temp_dir()` 默认等于 `std::env::temp_dir()`。 |
| 4 | `OnceLock` 幂等/冲突 | 独立集成测试：`init_app_paths` 同路径重复 `Ok`、异路径 `Err(CoreError::Config)`；`app_paths()` 等于注入值；`init_platform_capabilities` 同样。 |
| 5 | 桌面缓存兼容 | 未注入时 `cache_dir() == data_dir()`，`artwork_cache_dir`/`thumb_cache_dir`/`extracted_subtitle_cache_dir`/`lyrics_cache_dir` 路径与现 main 完全一致；`default_screenshot_dir`/`default_export_dir` 未注入仍先走 `UserDirs`；`Config::load`/`save`/`library.db` schema 无变化。 |
| 6 | 注入后派生路径 | 注入 `AppPaths`（独立进程）后 `config_file_path` 落 `config_dir`、`database_file_path` 落 `data_dir`、缓存落 `cache_dir`、`default_screenshot_dir`/`default_export_dir` 落 `data_dir/screenshots`/`exports`、`export.rs:1011` 与 `stream.rs:365` 临时文件落 `temp_dir`（可用 `extract_embedded_subtitle_for_export_in`/`YtdlConfigFile::prepare` 及自定义 `temp_dir` 辅助测试验证）。 |
| 7 | 外部工具默认/注入类型 | `PlatformCapabilities::default()` 在 Linux 桌面为 `true/true`；`mobile_disabled()` 为 `false/false`；serde 缺字段使用默认；`detect_ffmpeg_binary_with(Some(existing_fake), mobile_disabled()) == None`；`detect_ytdl_binary_with` 同理；`all_available()` 返回 `Some(fake)`。 |
| 8 | 导出/字幕/yt-dlp 移动降级 | `ensure_ffmpeg_available(mobile_disabled())` 为 `Err(ExportError::FfmpegNotFound)`；`ensure_ytdl_available(mobile_disabled())` 为 `Err(CoreError::InvalidInput(_))`；`resolve_ytdl_playlist_with(mobile_disabled())` 不 spawn 进程；`extract_embedded_subtitle_to_cache` 能力关闭路径返回明确错误。 |
| 9 | 桌面回归 | 既有 `lumina-core` 全部测试通过（含 `LUMINA_*` 测试、导出假脚本/真实 ffmpeg 测试、yt-dlp 假脚本测试、内嵌字幕提取测试、`contact_sheet_text` 既有 CJK/系统字体测试、`config.rs` 文档漂移测试）；`lumina-ui`/`lumina-backend-mpv`/workspace 编译测试不回归。 |
| 10 | Android 字体回落 | Linux 主机：`load_fonts_from_dirs` 跳过不存在目录、统计存在目录；空字体目录 `FontSet::from_database` 的 `primary_index()` 为 `None` 且绘制输出与 `draw_bitmap_text` 完全一致（ASCII 5x7 降级保持）；`ANDROID_FONT_DIRS` 首项 `/system/fonts` 且含 `/product/fonts`。 |
| 11 | `cfg` 谓词审查 | 新代码中无裸 `#[cfg(target_os = "linux")]` 推断桌面；OHOS 目标 `aarch64-unknown-linux-ohos` 下 `default_external_tools_enabled()` 为 `false`（静态审查/`cargo check` 可验证，若工具链可用）；无新增桌面依赖。 |
| 12 | 文档漂移与格式 | `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked` 通过；`docs/CONFIGURATION.md` 与 `Config` 键漂移测试通过；可选 OHOS `cargo check --locked --target aarch64-unknown-linux-ohos -p lumina-core -p lumina-backend-ohos -p lumina-ohos-bridge` 通过。 |

建议验收命令（Compass 在 `lumina-core` 改造后运行）：

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p lumina-core --locked
cargo test --workspace --locked
# 若本机有 OHOS CLT 工具链：
cargo check --locked --target aarch64-unknown-linux-ohos \
  -p lumina-core -p lumina-backend-ohos -p lumina-ohos-bridge
```

### 5.4 兼容性与风险

1. **环境变量优先级变化**：`AppPaths` 注入 > `LUMINA_*` env > `directories`。桌面不注入时完全沿用旧优先级；OHOS/Android bridge 若迁移后仍残留旧 `set_var`（或外部调用同时设 env 与注入不同目录），注入会覆盖 env。迁移时应同时删除 `set_var`，并在 bridge 冲突检查中保证同进程只初始化一次。
2. **`config_dir()`/`data_dir()` 兼容回落**：极端无 `BaseDirs` 环境从相对 `./lumina-player` 改为绝对 `<std::env::temp_dir()>/lumina-player` 并记录 warning；仅影响本来就会写到错误 cwd 的异常环境。`try_*` 为移动 FFI 提供显式错误，FFI 应优先使用注入路径而非依赖回落。
3. **缓存目录仅注入时迁移**：桌面未注入时 `cache_dir` 仍等于 `data_dir`，避免桌面用户缓存位置变化；注入后 `cache_dir` 独立（iOS `Library/Caches` 可被系统清理，配置/数据库仍在 `data_dir`/`config_dir`）。`sub_search` 下载字幕仍放在 `data_dir`，不会被系统当缓存清理。
4. **`temp_dir` 与原子写**：导出字幕临时文件改到 `AppPaths::temp_dir`（`export.rs:1011`），与 ffmpeg 输出同临时目录；`export.rs` 最终文件发布仍用输出目标同目录临时文件（第 1313-1324 行），不受 temp_dir 跨文件系统影响。`stream.rs` yt-dlp 私有配置临时文件改到 `temp_dir` 并保持 0600 权限与 Drop 删除。
5. **能力门控使用现有错误变体**：不新增 `CoreError`/`ExportError` 枚举变体，避免破坏外部穷尽匹配和桥接错误映射；移动端导出返回 `ExportError::FfmpegNotFound`，字幕/yt-dlp 返回 `CoreError::InvalidInput` 稳定文案。若后续需要专门错误码，再作为独立 additive 变更评审。
6. **全局 `OnceLock` 不可重置**：`init_app_paths`/`init_platform_capabilities` 是进程级一次安装（重复同值幂等）。测试应使用纯 helper/独立集成测试二进制，避免并行测试污染；多实例/热重启宿主应在进程生命周期边界重建。
7. **`PlatformCapabilities` 默认值**：Android/iOS/OHOS 编译期关闭外部工具符合沙箱限制；桌面保持开启。未来若移动端打包内置可执行工具或宿主提供外部能力，需真机验证后通过 `init_platform_capabilities(PlatformCapabilities::with_external_tools(...))` 显式开启，不要在校验前默认声明可用。
8. **Android 字体目录**：不同 ROM 的字体目录与字体集可能不同，`/apex/com.android.runtime/fonts` 对旧 Android 版本可能不存在（`is_dir()` 安全跳过）；完全无可用字体时仍优雅降级为 ASCII 5x7，不影响联系表 PNG 生成与不 panic。
9. **未迁移桥接**：Lantern 的 `crates/lumina-ohos-bridge/src/lib.rs` 与 Skiff 的 `crates/lumina-android-bridge/src/lib.rs` 在迁移前继续用 `std::env::set_var`；因 env 优先级保留，Compass 合入本规格后旧 bridge 不应回归。

### 5.5 未验证（本机 Linux 主机 / 静态审阅）

- **移动运行时与工具链全部未验证**：本机为 Linux，无 Android/iOS/OHOS 设备、模拟器、NDK、Xcode、HarmonyOS CLT；`lumina-core` 交叉编译到 Android/iOS/OHOS、`directories 6` 在真实沙箱中的 `BaseDirs`/`UserDirs` 返回值、`init_app_paths` 的真实 Android/iOS 集成、SQLite WAL/0600 权限在移动文件系统上的行为均未实测。
- **`PlatformCapabilities` 移动分支未在真机/交叉目标上运行**：`default_external_tools_enabled()` 的 Android/iOS/OHOS `cfg` 分支仅做静态代码审阅与当前 Linux 桌面测试；OHOS `aarch64-unknown-linux-ohos` 上 `target_os="linux", target_env="ohos"` 的排除逻辑及 `cargo check` 需 Beacon/Compass CI 或具备 CLT 的环境验证。无 OHOS CLT 时标记为未验证。
- **UI/FFI 未改**：本规格不含 `lumina-ui` 禁用控件逻辑、i18n 文案和 OHOS/Android bridge 的 `init_app_paths` 迁移，这些由 Compass/Lantern/Skiff 后续实现；现有桥接的 `set_var` 与新增注入并存时的端到端行为未验证。
- **Android `fontdb` 真实加载未验证**：Linux 主机仅验证非 Android 路径、辅助目录过滤与位图降级；`/system/fonts`、`/product/fonts`、`/apex/com.android.runtime/fonts` 在 Android 设备上的可读性、字体解析、中文/CJK 字形渲染与内存映射行为均未验证。
- **外部工具真实缺失路径未在移动设备验证**：桌面用注入能力测试 `detect_*`/`ensure_*` 纯逻辑；移动端真实 spawn 限制、裁剪后的 UI 入口行为、`ExportFfmpegNotFound`/`InvalidInput` 文案展示效果未在设备上验证。
- **CI 覆盖**：当前 `.github/workflows/ci.yml` 仅 Linux 桌面验证；Android/iOS 编译检查与 OHOS 检查（若 CI 工具链可用）需 Beacon 后续接入，本文列出的移动端运行时结论均属未验证。
