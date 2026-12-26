use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;

use crate::home::Home;

/// A daemon of the app takes these from its own settings, so that whoever set one for a shell does
/// not change it by accident.
const SETTINGS: [&str; 55] = [
    "MCP_DEBUG",
    "OPENAI_STT_BASE_URL",
    "OPENAI_TTS_BASE_URL",
    "PASEO_ALLOWED_HOSTS",
    "PASEO_APP_BASE_URL",
    "PASEO_CORS_ORIGINS",
    "PASEO_DICTATION_ENABLED",
    "PASEO_DICTATION_LANGUAGE",
    "PASEO_DICTATION_LOCAL_STT_MODEL",
    "PASEO_DICTATION_STT_PROVIDER",
    "PASEO_GIT_CONCURRENCY",
    "PASEO_GIT_MAX_PROCESSES_PER_SECOND",
    "PASEO_GIT_MAX_PROCESS_CONCURRENCY",
    "PASEO_HOSTNAMES",
    "PASEO_LISTEN",
    "PASEO_LOCAL_MODELS_DIR",
    "PASEO_LOG",
    "PASEO_LOG_CONSOLE_FORMAT",
    "PASEO_LOG_CONSOLE_LEVEL",
    "PASEO_LOG_FILE_LEVEL",
    "PASEO_LOG_FILE_PATH",
    "PASEO_LOG_FILE_ROTATE_COUNT",
    "PASEO_LOG_FILE_ROTATE_SIZE",
    "PASEO_LOG_FORMAT",
    "PASEO_LOG_LEVEL",
    "PASEO_LOG_ROTATE_COUNT",
    "PASEO_LOG_ROTATE_SIZE",
    "PASEO_PASSWORD",
    "PASEO_PLUGIN_REGISTRY",
    "PASEO_RELAY_ENABLED",
    "PASEO_RELAY_ENDPOINT",
    "PASEO_RELAY_PUBLIC_ENDPOINT",
    "PASEO_RELAY_PUBLIC_USE_TLS",
    "PASEO_RELAY_USE_TLS",
    "PASEO_SERVICE_PROXY_ENABLED",
    "PASEO_SERVICE_PROXY_LISTEN",
    "PASEO_SERVICE_PROXY_PUBLIC_BASE_URL",
    "PASEO_TRUSTED_PROXIES",
    "PASEO_VOICE_LANGUAGE",
    "PASEO_VOICE_LLM_PROVIDER",
    "PASEO_VOICE_LOCAL_STT_MODEL",
    "PASEO_VOICE_LOCAL_TTS_MODEL",
    "PASEO_VOICE_LOCAL_TTS_SPEAKER_ID",
    "PASEO_VOICE_LOCAL_TTS_SPEED",
    "PASEO_VOICE_MODE_ENABLED",
    "PASEO_VOICE_STT_PROVIDER",
    "PASEO_VOICE_TTS_PROVIDER",
    "PASEO_VOICE_TURN_DETECTION_PROVIDER",
    "PASEO_WEB_UI_DIST_DIR",
    "PASEO_WEB_UI_ENABLED",
    "PORT",
    "STT_CONFIDENCE_THRESHOLD",
    "STT_MODEL",
    "TTS_MODEL",
    "TTS_VOICE",
];

/// The variables for the daemon. `own` are those of the app, `cli` is the command for agents and
/// terminals.
pub fn environment(
    own: impl IntoIterator<Item = (OsString, OsString)>,
    home: &Home,
    cli: Option<&Path>,
) -> BTreeMap<OsString, OsString> {
    let mut variables: BTreeMap<_, _> = own.into_iter().collect();
    for name in SETTINGS.iter().chain(&["PASEO_HOST"]) {
        variables.remove(OsString::from(name).as_os_str());
    }
    let mut set = |name: &str, value: OsString| variables.insert(name.into(), value);
    set("PASEO_HOME", home.path().into());
    set("PASEO_DESKTOP_MANAGED", "1".into());
    set("PASEO_NODE_ENV", "production".into());
    if let Some(cli) = cli {
        set("PASEO_CLI", cli.into());
    }
    variables
}
