use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use shikiban_core::config::Config;
use shikiban_core::error::{ErrorCode, UiError};
use shikiban_core::state::AppState;
use shikiban_infra::setup::ReifuUpdateNotice;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::app::ManagedRuntime;
use crate::commands::run_blocking;
use crate::error::{lock_error, CommandResult};
use crate::runs::Runs;
use crate::setup::SetupManager;

#[derive(Clone, Serialize)]
pub struct AppUpdateNotice {
    current: String,
    version: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Product {
    Reifu,
    Shikiban,
}

type InstallTask<'a> = Pin<Box<dyn Future<Output = CommandResult<()>> + Send + 'a>>;

trait AppInstaller: Send + Sync {
    fn install(&self) -> InstallTask<'_>;
}

impl AppInstaller for Update {
    fn install(&self) -> InstallTask<'_> {
        Box::pin(async {
            self.download_and_install(|_, _| {}, || {})
                .await
                .map_err(app_error)
        })
    }
}

struct PendingUpdate {
    notice: AppUpdateNotice,
    installer: Arc<dyn AppInstaller>,
}

#[derive(Default)]
struct Notices {
    reifu: Option<ReifuUpdateNotice>,
    reifu_path: String,
    shikiban: Option<PendingUpdate>,
    reifu_check: u64,
    shikiban_check: u64,
}

#[derive(Serialize)]
pub struct UpdateNotices {
    reifu: Option<ReifuUpdateNotice>,
    shikiban: Option<AppUpdateNotice>,
}

#[derive(Default)]
pub struct Updates {
    notices: Mutex<Notices>,
    updating: Mutex<bool>,
}

pub const RUN_BUSY: &str = "ランが終わってから更新できます";
pub const SETUP_BUSY: &str = "導入が終わってから更新できます";

impl Updates {
    pub fn allow_start(&self) -> CommandResult<MutexGuard<'_, bool>> {
        let updating = self.updating.lock().map_err(|_| lock_error())?;
        if *updating {
            return Err(UiError::new(
                ErrorCode::Busy,
                "更新が終わってから実行できます",
            ));
        }
        Ok(updating)
    }

    fn reserve(
        &self,
        run_busy: impl FnOnce() -> CommandResult<bool>,
        setup_busy: impl FnOnce() -> CommandResult<bool>,
    ) -> CommandResult<UpdateReservation<'_>> {
        let mut updating = self.allow_start()?;
        if run_busy()? {
            return Err(UiError::new(ErrorCode::Busy, RUN_BUSY));
        }
        if setup_busy()? {
            return Err(UiError::new(ErrorCode::Busy, SETUP_BUSY));
        }
        *updating = true;
        Ok(UpdateReservation(&self.updating))
    }
}

struct UpdateReservation<'a>(&'a Mutex<bool>);
impl Drop for UpdateReservation<'_> {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(|err| err.into_inner()) = false;
    }
}

fn visible(version: &str, skipped: Option<&str>) -> bool {
    skipped != Some(version)
}

#[tauri::command]
pub fn get_update_notices(app: AppHandle) -> CommandResult<UpdateNotices> {
    let managed = app.state::<ManagedRuntime>();
    let runtime = managed.0.lock().map_err(|_| lock_error())?;
    let updates = app.state::<Updates>();
    let notices = updates.notices.lock().map_err(|_| lock_error())?;
    Ok(notices.visible(&runtime.state, &runtime.config.general.reifu_path))
}

impl Notices {
    fn visible(&self, state: &AppState, reifu_path: &str) -> UpdateNotices {
        UpdateNotices {
            reifu: self.reifu.clone().filter(|notice| {
                self.reifu_path == reifu_path
                    && (notice.required
                        || visible(&notice.version, state.skipped_reifu_update.as_deref()))
            }),
            shikiban: self
                .shikiban
                .as_ref()
                .map(|pending| pending.notice.clone())
                .filter(|notice| {
                    visible(&notice.version, state.skipped_shikiban_update.as_deref())
                }),
        }
    }
}

pub fn schedule_reifu<R: Runtime>(app: &AppHandle<R>, config: Config) {
    let Some(updates) = app.try_state::<Updates>() else {
        return;
    };
    let generation = {
        let Ok(mut notices) = updates.notices.lock() else {
            return;
        };
        notices.reifu_check += 1;
        notices.reifu_check
    };
    let service = app.state::<SetupManager>().service();
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let notice = service.check_reifu_update(&config);
        let updates = app.state::<Updates>();
        if let Ok(mut notices) = updates.notices.lock() {
            if notices.reifu_check == generation {
                notices.reifu = notice;
                notices.reifu_path = config.general.reifu_path;
                drop(notices);
                let _ = app.emit("updates-changed", ());
            }
        };
    });
}

fn app_error(err: impl std::fmt::Display) -> UiError {
    UiError::new(
        ErrorCode::SetupFailed,
        format!("shikiban の更新に失敗しました（{err}）"),
    )
}

async fn fetch_shikiban_update(
    app: &AppHandle,
) -> tauri_plugin_updater::Result<Option<PendingUpdate>> {
    let update = app
        .updater_builder()
        .timeout(Duration::from_secs(10))
        .build()?
        .check()
        .await?;
    Ok(update.map(|update| PendingUpdate {
        notice: AppUpdateNotice {
            current: update.current_version.clone(),
            version: update.version.clone(),
        },
        installer: Arc::new(update),
    }))
}

impl Updates {
    async fn check_shikiban<E>(
        &self,
        check: impl Future<Output = Result<Option<PendingUpdate>, E>>,
        notify: impl FnOnce(),
    ) -> CommandResult<()> {
        let generation = {
            let mut notices = self.notices.lock().map_err(|_| lock_error())?;
            notices.shikiban_check += 1;
            notices.shikiban_check
        };
        let result = check.await;
        let failed = result.is_err();
        let mut notices = self.notices.lock().map_err(|_| lock_error())?;
        if notices.shikiban_check == generation {
            notices.shikiban = result.ok().flatten();
            drop(notices);
            notify();
        }
        if failed {
            return Err(UiError::new(
                ErrorCode::SetupFailed,
                "確かめられませんでした",
            ));
        }
        Ok(())
    }

    async fn install_shikiban(&self, version: &str) -> CommandResult<()> {
        let installer = self
            .notices
            .lock()
            .map_err(|_| lock_error())?
            .shikiban
            .as_ref()
            .filter(|pending| pending.notice.version == version)
            .map(|pending| Arc::clone(&pending.installer))
            .ok_or_else(unavailable)?;
        installer.install().await
    }
}

fn unavailable() -> UiError {
    UiError::new(ErrorCode::SetupFailed, "更新の知らせが変わりました")
}

#[tauri::command]
pub async fn check_shikiban_update(app: AppHandle) -> CommandResult<()> {
    app.state::<Updates>()
        .check_shikiban(fetch_shikiban_update(&app), || {
            let _ = app.emit("updates-changed", ());
        })
        .await
}

#[tauri::command]
pub fn skip_update(product: Product, version: String, app: AppHandle) -> CommandResult<()> {
    let current = get_update_notices(app.clone())?;
    let allowed = match product {
        Product::Reifu => current
            .reifu
            .is_some_and(|notice| !notice.required && notice.version == version),
        Product::Shikiban => current
            .shikiban
            .is_some_and(|notice| notice.version == version),
    };
    if !allowed {
        return Ok(());
    }
    let managed = app.state::<ManagedRuntime>();
    let mut runtime = managed.0.lock().map_err(|_| lock_error())?;
    let mut next = runtime.state.clone();
    match product {
        Product::Reifu => next.skipped_reifu_update = Some(version),
        Product::Shikiban => next.skipped_shikiban_update = Some(version),
    }
    runtime.state_store.save(&next)?;
    runtime.state = next;
    let _ = app.emit("updates-changed", ());
    Ok(())
}

#[tauri::command]
pub async fn apply_update(
    product: Product,
    version: String,
    app: AppHandle,
) -> CommandResult<String> {
    let updates = app.state::<Updates>();
    let _reservation = updates.reserve(
        || app.state::<Runs>().busy(),
        || app.state::<SetupManager>().is_installing(),
    )?;
    match product {
        Product::Reifu => {
            let managed = app.state::<ManagedRuntime>();
            let config = {
                let runtime = managed.0.lock().map_err(|_| lock_error())?;
                let notices = updates.notices.lock().map_err(|_| lock_error())?;
                if !notices
                    .visible(&runtime.state, &runtime.config.general.reifu_path)
                    .reifu
                    .is_some_and(|notice| notice.version == version)
                {
                    return Err(unavailable());
                }
                runtime.config.clone()
            };
            let service = app.state::<SetupManager>().service();
            let updated_path = config.general.reifu_path.clone();
            let message = run_blocking(move || service.update_reifu(&config)).await?;
            let current_config = managed.0.lock().map_err(|_| lock_error())?.config.clone();
            if current_config.general.reifu_path == updated_path {
                {
                    let mut notices = updates.notices.lock().map_err(|_| lock_error())?;
                    notices.reifu_check += 1;
                    notices.reifu = None;
                }
                let _ = app.emit("updates-changed", ());
                crate::setup::schedule_check(&app, current_config)?;
            }
            Ok(message)
        }
        Product::Shikiban => {
            if !get_update_notices(app.clone())?
                .shikiban
                .is_some_and(|notice| notice.version == version)
            {
                return Err(unavailable());
            }
            updates.install_shikiban(&version).await?;
            Ok("shikiban を更新しました".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::commands::tests::fake_reifu_executable;
    use shikiban_infra::setup::{
        HttpClient, HttpResponse, OsSetupCommandRunner, OsSetupEnv, SetupService, WinPathRegistry,
    };

    struct NoHttp;

    impl HttpClient for NoHttp {
        fn get(&self, url: &str, _: Duration, _: usize) -> CommandResult<HttpResponse> {
            panic!("unexpected HTTP request to {url}");
        }
    }

    #[test]
    fn fake_reifu_reports_required_available_current_and_failed_checks() {
        let mut config = Config::default();
        config.general.reifu_path = fake_reifu_executable().into();
        let fake = |scenario: &str| {
            SetupService::with_deps(
                Arc::new(OsSetupEnv),
                Arc::new(WinPathRegistry),
                Arc::new(NoHttp),
                Arc::new(OsSetupCommandRunner),
            )
            .with_extra_env(vec![("FAKE_REIFU_SCENARIO".into(), scenario.into())])
        };
        let old = fake("old_version");
        let notice = old.check_reifu_update(&config).unwrap();
        assert_eq!(
            (
                notice.current.as_str(),
                notice.version.as_str(),
                notice.required
            ),
            ("0.19.0", "0.20.0", true)
        );
        assert_eq!(
            old.require_current_reifu(&config).unwrap_err().message,
            "reifu を更新してください（v0.20.0 以上が必要）"
        );
        let new = fake("ok");
        let notice = new.check_reifu_update(&config).unwrap();
        assert_eq!(
            (
                notice.current.as_str(),
                notice.version.as_str(),
                notice.required
            ),
            ("0.20.0", "0.20.1", false)
        );
        assert!(fake("check_error").check_reifu_update(&config).is_none());
        assert!(fake("up_to_date").check_reifu_update(&config).is_none());
        assert_eq!(
            new.update_reifu(&config).unwrap(),
            "reifu を v0.20.1 に更新しました"
        );
        assert_eq!(
            fake("old_update_supported").update_reifu(&config).unwrap(),
            "reifu を v0.20.1 に更新しました"
        );
        assert_eq!(
            fake("update_error")
                .update_reifu(&config)
                .unwrap_err()
                .message,
            "この場所の reifu は更新できません"
        );
    }

    #[test]
    fn update_reservation_blocks_runs_installs_and_parallel_updates() {
        let updates = Updates::default();
        assert_eq!(
            updates
                .reserve(|| Ok(true), || Ok(false))
                .err()
                .unwrap()
                .message,
            RUN_BUSY
        );
        assert_eq!(
            updates
                .reserve(|| Ok(false), || Ok(true))
                .err()
                .unwrap()
                .message,
            SETUP_BUSY
        );
        let reservation = updates.reserve(|| Ok(false), || Ok(false)).unwrap();
        assert!(updates.allow_start().is_err());
        assert!(updates.reserve(|| Ok(false), || Ok(false)).is_err());
        drop(reservation);
        assert!(updates.allow_start().is_ok());
    }

    #[test]
    fn release_updates_use_the_required_endpoint_key_and_signed_artifacts() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(config["bundle"]["createUpdaterArtifacts"], true);
        assert_eq!(
            config["plugins"]["updater"]["endpoints"][0],
            "https://github.com/withnic/shikiban/releases/latest/download/latest.json"
        );
        assert_eq!(config["plugins"]["updater"]["pubkey"],
            "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEUyOTg3MTJBOTVDOUQwMDYKUldRRzBNbVZLbkdZNHZaaVRVeDlld053aGdYbGlnMVhCakxZL3N0d2dNZkZHVmFoaytJUlJ1enEK");
        let workflow = include_str!("../../.github/workflows/release.yml");
        let (before_build, build_and_publish) = workflow.split_once("- name: Build").unwrap();
        let (build, publish) = build_and_publish
            .split_once("- name: Publish release")
            .unwrap();
        for part in [before_build, publish] {
            assert!(!part.contains("TAURI_SIGNING_PRIVATE_KEY"));
        }
        assert!(build.contains("secrets.TAURI_SIGNING_PRIVATE_KEY"));
        assert!(build.contains("secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD"));
        for artifact in [".sig", "latest.json", "checksums.txt"] {
            assert!(publish.contains(artifact));
        }
    }

    #[derive(Default)]
    struct FakeInstaller {
        calls: AtomicUsize,
        fail: bool,
    }

    impl AppInstaller for FakeInstaller {
        fn install(&self) -> InstallTask<'_> {
            Box::pin(async {
                self.calls.fetch_add(1, Ordering::Relaxed);
                if self.fail {
                    return Err(app_error("署名が一致しません"));
                }
                Ok(())
            })
        }
    }

    #[test]
    fn substitute_app_update_checks_skips_installs_and_reports_failure() {
        tauri::async_runtime::block_on(async {
            let updates = Updates::default();
            let good = Arc::new(FakeInstaller::default());
            let bad = Arc::new(FakeInstaller {
                fail: true,
                ..FakeInstaller::default()
            });
            let pending = |version: &str, installer: Arc<dyn AppInstaller>| PendingUpdate {
                notice: AppUpdateNotice {
                    current: "0.1.3".into(),
                    version: version.into(),
                },
                installer,
            };
            let read = |state: &AppState| updates.notices.lock().unwrap().visible(state, "");
            let mut state = AppState::default();
            updates
                .check_shikiban(
                    async { Ok::<_, ()>(Some(pending("0.1.4", good.clone()))) },
                    || {},
                )
                .await
                .unwrap();
            assert_eq!(read(&state).shikiban.unwrap().version, "0.1.4");
            assert_eq!(good.calls.load(Ordering::Relaxed), 0);
            updates.install_shikiban("0.1.4").await.unwrap();
            assert_eq!(good.calls.load(Ordering::Relaxed), 1);
            state.skipped_shikiban_update = Some("0.1.4".into());
            assert!(read(&state).shikiban.is_none());
            updates
                .check_shikiban(
                    async { Ok::<_, ()>(Some(pending("0.1.5", bad.clone()))) },
                    || {},
                )
                .await
                .unwrap();
            assert_eq!(read(&state).shikiban.unwrap().version, "0.1.5");
            assert!(updates.install_shikiban("0.1.4").await.is_err());
            assert!(updates
                .install_shikiban("0.1.5")
                .await
                .unwrap_err()
                .message
                .contains("署名"));
            assert_eq!(bad.calls.load(Ordering::Relaxed), 1);
            let err = updates
                .check_shikiban(async { Err(()) }, || {})
                .await
                .unwrap_err();
            assert_eq!(err.message, "確かめられませんでした");
            assert!(read(&state).shikiban.is_none());
        });
    }

    #[test]
    fn only_the_skipped_reifu_version_is_hidden_and_required_updates_are_visible() {
        let dir = tempfile::tempdir().unwrap();
        let store = shikiban_infra::store::StateStore::new(dir.path());
        let state = AppState {
            skipped_reifu_update: Some("0.20.1".into()),
            skipped_shikiban_update: Some("0.1.4".into()),
            ..AppState::default()
        };
        store.save(&state).unwrap();
        let saved = store.load();
        assert!(saved.warning.is_none());
        assert_eq!(saved.state, state);
        let state = saved.state;
        let mut notices = Notices {
            reifu: Some(ReifuUpdateNotice {
                current: "0.20.0".into(),
                version: "0.20.1".into(),
                required: false,
            }),
            ..Notices::default()
        };
        assert!(notices.visible(&state, "").reifu.is_none());
        notices.reifu.as_mut().unwrap().version = "0.20.2".into();
        assert_eq!(notices.visible(&state, "").reifu.unwrap().version, "0.20.2");
        assert!(notices.visible(&state, "different reifu").reifu.is_none());
        notices.reifu = Some(ReifuUpdateNotice {
            current: "0.19.0".into(),
            version: "0.20.0".into(),
            required: true,
        });
        assert!(
            notices
                .visible(
                    &AppState {
                        skipped_reifu_update: Some("0.20.0".into()),
                        ..state
                    },
                    ""
                )
                .reifu
                .unwrap()
                .required
        );
    }
}
