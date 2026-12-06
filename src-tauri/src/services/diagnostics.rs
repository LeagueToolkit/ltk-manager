//! The diagnostics service: the diagnostic suite, League's own diagnostics, and the incidents
//! the patcher records.
//!
//! `run_diagnostics` resolves the delivered hook DLL the injector loads into the
//! game, snapshots settings, and runs every check in
//! [`ltk_manager_runtime::diagnostics::run_all`]. It never returns an error, since
//! checks that fail to gather data report `Severity::Warn` or `Severity::Bad`
//! instead. The incident commands read the store the patcher thread writes.

use super::desktop::shell::reveal_in_explorer_inner;
use crate::error::{AppError, AppResult, IpcResult};
use crate::mods::ModLibraryState;
use crate::patcher::PatcherDeliveryState;
use crate::state::{GameStoreState, IncidentStoreState, SettingsState};
use ltk_manager_base::advisory::AdvisoryCode;
use ltk_manager_base::config::Config;
use ltk_manager_core::advisories::ShownAdvisory;
use ltk_manager_core::mod_trace::{ModTrace, ModTracer, TraceSubject};
use ltk_manager_runtime::diagnostics::ids::LogIds;
use std::sync::Arc;

use crate::telemetry::errors::UiError;
use crate::telemetry::TelemetryState;
use ltk_manager_runtime::diagnostics::incident::Incident;
use ltk_manager_runtime::diagnostics::token::{DecodedIncident, IncidentToken};
use ltk_manager_runtime::diagnostics::{run_all, CheckCtx, DiagnosticReport};
use std::path::PathBuf;
use tauri::{AppHandle, Manager, State};

#[tauri::command]
#[specta::specta]
pub fn run_diagnostics(
    app_handle: AppHandle,
    settings: State<SettingsState>,
) -> IpcResult<DiagnosticReport> {
    IpcResult::ok(run_diagnostics_inner(&app_handle, &settings))
}

/// Returns the commands that stop League running as administrator, or `null` if it does not.
#[tauri::command]
#[specta::specta]
pub fn league_admin_fix_command() -> IpcResult<Option<String>> {
    IpcResult::ok(ltk_manager_runtime::diagnostics::league_admin_fix_command())
}

/// Launch an elevated PowerShell window so the user can run a fix command.
///
/// On click of a "Run as administrator" button in the diagnostics UI, the
/// frontend copies the command to the clipboard and then calls this command.
/// We `ShellExecuteW` PowerShell with the `runas` verb (UAC prompt), then
/// `-NoExit` so the window stays open. When `with_banner` is true a short
/// hint line is printed up front telling the user the command is on their
/// clipboard and they should paste (Ctrl+V or right-click) and press Enter.
///
/// Why not auto-execute the command? Auto-running registry deletes from a
/// freshly-elevated PowerShell with no review step is a footgun — the user
/// should at least see the command they're about to execute. Paste-then-Enter
/// is one extra keystroke and gives them a chance to bail out.
///
/// The command is `async` because the UAC prompt moves focus off the manager window, and a sync
/// plugin command holds the main thread that the focus event waits on.
#[tauri::command]
#[specta::specta]
pub async fn open_elevated_terminal(with_banner: bool) -> IpcResult<()> {
    open_elevated_terminal_inner(with_banner).into()
}

#[cfg(target_os = "windows")]
fn open_elevated_terminal_inner(with_banner: bool) -> AppResult<()> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    // Build a `-NoExit -Command "..."` argument string. With a banner we
    // print one cyan hint line, then return control to the prompt. The
    // command itself is on the clipboard (frontend put it there) and was
    // already visible in the diagnostics UI — re-printing it here only
    // creates noise.
    let args = if with_banner {
        "-NoExit -Command \"Write-Host 'LTK Manager: paste the fix command (Ctrl+V), review it, then press Enter.' -ForegroundColor Cyan; Write-Host ''\"".to_string()
    } else {
        "-NoExit".to_string()
    };

    let exe = to_wide("powershell.exe");
    let verb = to_wide("runas");
    let args_w = to_wide(&args);

    // SAFETY: all pointers are null-terminated wide strings owned by the
    // local Vec<u16>s above; ShellExecuteW returns a pseudo-HINSTANCE we
    // only use as an integer error code.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            exe.as_ptr(),
            args_w.as_ptr(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };

    // ShellExecuteW: values <= 32 indicate failure. Most common: 5 (access
    // denied — user clicked No on UAC) or 2 (file not found).
    if (result as usize) > 32 {
        Ok(())
    } else {
        Err(AppError::Other(format!(
            "Failed to launch elevated terminal (ShellExecute code {})",
            result as usize
        )))
    }
}

#[cfg(not(target_os = "windows"))]
fn open_elevated_terminal_inner(_with_banner: bool) -> AppResult<()> {
    Err(AppError::Other(
        "Elevated terminal launch is only supported on Windows".to_string(),
    ))
}

/// Returns the context that the System checks run over, for the install that `config` names.
///
/// `data_dir` is the data directory that `config` selects. The patcher DLL is the build that
/// `delivery` holds for a session started from `config`, if one is staged.
pub(crate) fn check_ctx(
    config: &Config,
    data_dir: Option<PathBuf>,
    delivery: &PatcherDeliveryState,
) -> CheckCtx {
    let patcher_dll_path = delivery.delivery().and_then(|delivery| {
        delivery.staged_dll_path(
            crate::patcher::delivery::channel(config),
            crate::patcher::delivery::now(),
        )
    });
    CheckCtx {
        league_path: config.league_path.clone(),
        mod_storage_path: data_dir,
        mod_storage_is_default: config.mod_storage_path.is_none(),
        patcher_dll_path,
        manager_exe: std::env::current_exe().ok(),
    }
}

fn run_diagnostics_inner(
    app_handle: &AppHandle,
    settings: &State<SettingsState>,
) -> DiagnosticReport {
    let config = settings.config();
    let checks = run_all(&check_ctx(
        &config,
        crate::data_location::data_dir(app_handle, &config),
        &app_handle.state::<PatcherDeliveryState>(),
    ));
    let generated_at = chrono::Utc::now().to_rfc3339();
    DiagnosticReport {
        generated_at,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        checks,
    }
}

/// Every incident the store holds, newest first.
#[tauri::command]
#[specta::specta]
pub fn list_incidents(incidents: State<IncidentStoreState>) -> IpcResult<Vec<Incident>> {
    incidents.0.list().into()
}

/// Marks an incident dismissed. The verdict line goes, and the row dims.
#[tauri::command]
#[specta::specta]
pub fn dismiss_incident(id: String, incidents: State<IncidentStoreState>) -> IpcResult<()> {
    incidents.0.dismiss(&id).into()
}

/// Returns the advisories that the app shows: those of the last overlay build, then those
/// of the newest game if that game ended after the build. A muted advisory is among them,
/// marked as muted.
#[tauri::command]
#[specta::specta]
pub fn list_advisories(
    settings: State<SettingsState>,
    library: State<ModLibraryState>,
    games: State<GameStoreState>,
) -> IpcResult<Vec<ShownAdvisory>> {
    ShownAdvisory::list(&library.0, &settings.config(), &games.0).into()
}

/// Mutes the advisory `code` for the mod `mod_id`, so the session bar and the mod card
/// leave it out. The mute ends when the content or the priority of the mod changes.
#[tauri::command]
#[specta::specta]
pub fn mute_advisory(
    code: AdvisoryCode,
    mod_id: String,
    settings: State<SettingsState>,
    library: State<ModLibraryState>,
) -> IpcResult<()> {
    library
        .0
        .mute_advisory(&settings.config(), code, &mod_id)
        .into()
}

/// Returns why the mod or the project `subject` did or did not reach the last game: one
/// row for each source, ending at the first row that fails.
#[tauri::command]
#[specta::specta]
pub fn mod_trace(
    subject: TraceSubject,
    settings: State<SettingsState>,
    library: State<ModLibraryState>,
    games: State<GameStoreState>,
) -> IpcResult<ModTrace> {
    let config = settings.config();
    let ids = LogIds::global();
    ModTracer {
        library: &library.0,
        config: &config,
        games: &games.0,
        run_started_at: ids.run_started_at(),
        game_open: ids.game().is_some(),
    }
    .trace(&subject)
    .into()
}

/// Marks every undismissed incident dismissed, and answers the ids it touched.
#[tauri::command]
#[specta::specta]
pub fn dismiss_all_incidents(incidents: State<IncidentStoreState>) -> IpcResult<Vec<String>> {
    incidents.0.dismiss_all().into()
}

/// Reveals the incident's game log in the file manager.
#[tauri::command]
#[specta::specta]
pub fn reveal_game_log(id: String, incidents: State<IncidentStoreState>) -> IpcResult<()> {
    reveal_game_log_inner(&id, &incidents).into()
}

fn reveal_game_log_inner(id: &str, incidents: &State<IncidentStoreState>) -> AppResult<()> {
    let incident = find_incident(incidents, id)?;
    let Some(path) = incident.game_log_path() else {
        return Err(AppError::Other(
            "This incident has no game log to open".to_string(),
        ));
    };
    reveal_in_explorer_inner(&path.to_string_lossy())
}

/// The incident as the text a support thread wants, with its token on the
/// second line. `hints` are the verdict's hints as the catalog renders them.
#[tauri::command]
#[specta::specta]
pub fn incident_report(
    id: String,
    hints: Vec<String>,
    incidents: State<IncidentStoreState>,
) -> IpcResult<String> {
    find_incident(&incidents, &id)
        .map(|incident| {
            let token = incident.token(env!("CARGO_PKG_VERSION"));
            incident.report_text(env!("CARGO_PKG_VERSION"), Some(&token), &hints)
        })
        .into()
}

/// The incident folded into one short string, for a URL or a chat.
#[tauri::command]
#[specta::specta]
pub fn incident_token(id: String, incidents: State<IncidentStoreState>) -> IpcResult<String> {
    find_incident(&incidents, &id)
        .map(|incident| incident.token(env!("CARGO_PKG_VERSION")))
        .into()
}

/// Reads a token back, from the token alone or from a pasted report or URL
/// that carries one, against this build's tables.
#[tauri::command]
#[specta::specta]
pub fn decode_incident_token(token: String) -> IpcResult<DecodedIncident> {
    decode_incident_token_inner(&token).into()
}

/// The errors read as sentences, because the decoder shows them as they are.
fn decode_incident_token_inner(text: &str) -> AppResult<DecodedIncident> {
    let token = IncidentToken::find_in(text)
        .ok_or_else(|| AppError::Other("The text holds no incident token.".to_string()))?;
    IncidentToken::decode(token)
        .map(|token| token.resolve())
        .map_err(|e| AppError::Other(e.to_string()))
}

fn find_incident(incidents: &State<IncidentStoreState>, id: &str) -> AppResult<Incident> {
    incidents
        .0
        .get(id)?
        .ok_or_else(|| AppError::Other(format!("Incident {id} not found")))
}

/// The pseudonym today's diagnostics would travel under, if any would.
///
/// Answers `None` when nothing is collected, so the Privacy card can say that
/// rather than show an identity that reaches no one.
#[tauri::command]
#[specta::specta]
pub fn telemetry_identity(telemetry: State<Arc<TelemetryState>>) -> IpcResult<Option<String>> {
    let identity = telemetry
        .handle()
        .identity()
        .map(|identity| identity.as_str().to_owned());
    AppResult::Ok(identity).into()
}

/// The number of frontend errors that one run writes to the log.
const UI_ERROR_LOG_LIMIT: u32 = 50;

/// Writes `error` to the log, at `error` with the target `ui`.
///
/// Writes nothing after `UI_ERROR_LOG_LIMIT` errors in one run, so that an error in a
/// render loop cannot fill the log file.
fn log_ui_error(error: &UiError) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static WRITTEN: AtomicU32 = AtomicU32::new(0);

    let written = WRITTEN.fetch_add(1, Ordering::Relaxed);
    if written >= UI_ERROR_LOG_LIMIT {
        return;
    }
    tracing::error!(
        target: "ui",
        route = error.route.as_deref().unwrap_or("/"),
        handled = error.handled,
        stack = ?error.stack,
        "{}: {}",
        error.name,
        error.message
    );
    if written + 1 == UI_ERROR_LOG_LIMIT {
        tracing::error!(target: "ui", "frontend error limit reached, later errors are not logged");
    }
}

/// Report a crash the frontend caught, which is its only route to the wire.
///
/// The frontend does not reach the network, so a boundary, a window error and a
/// rejection all come here and are queued on the one egress path.
#[tauri::command]
#[specta::specta]
pub fn track_ui_error(error: UiError) -> IpcResult<()> {
    log_ui_error(&error);
    crate::telemetry::report_ui_error(&error);
    AppResult::Ok(()).into()
}

/// Mint a new diagnostics secret, breaking the link to everything sent before.
///
/// Takes effect at once rather than at the next midnight, because a reader who
/// presses it is asking for the link to break now. Answers the new pseudonym.
#[tauri::command]
#[specta::specta]
pub fn reset_telemetry_secret(
    app_handle: AppHandle,
    settings: State<SettingsState>,
    telemetry: State<Arc<TelemetryState>>,
) -> IpcResult<Option<String>> {
    reset_telemetry_secret_inner(&app_handle, &settings, &telemetry).into()
}

fn reset_telemetry_secret_inner(
    app_handle: &AppHandle,
    settings: &State<SettingsState>,
    telemetry: &State<Arc<TelemetryState>>,
) -> AppResult<Option<String>> {
    let remote = telemetry.remote();
    let rebuilt = {
        let mut locked = settings.0.lock();
        locked.telemetry_secret = None;
        let (secret, _) = crate::telemetry::ensure_secret(&mut locked);
        crate::state::persist_settings(app_handle, &locked)?;
        crate::telemetry::build(app_handle, &locked, secret, &remote)
    };

    // What the old secret spooled would otherwise travel under the new
    // pseudonym, which is the link the reader just asked to break.
    telemetry.discard();
    telemetry.replace(rebuilt);

    Ok(telemetry
        .handle()
        .identity()
        .map(|identity| identity.as_str().to_owned()))
}

/// The diagnostics service's row of `services/table.rs`.
pub struct Table;

/// The plugin answering the diagnostics commands.
pub fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    super::plugin::<Table>().build()
}
