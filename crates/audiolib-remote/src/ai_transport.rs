// crates/audiolib-remote/src/ai_transport.rs
//! Shared dispatch for saved AI profiles, without implicit fallback.
use audiolib_ai::{
    AiError,
    config::{ApiKey, Profile, RequestMode},
    provider,
};
use std::sync::atomic::AtomicBool;
// One dispatch point for model discovery, connection probes and generation.
// Server mode never falls back to a client-side provider request.
/// Configured provider route.
pub enum AiTransport {
    Client,
    Server(Box<crate::RemoteClient>),
}

impl AiTransport {
    /// Bind credentials to the configured server, when selected.
    pub fn for_profile(
        profile: &Profile,
        root: &std::path::Path,
        settings: &audiolib_core::config::DataSourceSettings,
    ) -> audiolib_ai::Result<Self> {
        if profile.request_mode == RequestMode::Client {
            return Ok(Self::Client);
        }
        // Local-library mode retains the most recently selected server. Reading
        // its connection and credentials does not alter library/source state.
        let id = settings
            .legacy_profile_id()
            .ok_or(AiError::RelayUnavailable)?;
        let server = settings.profile(&id).ok_or(AiError::RelayUnavailable)?;
        let secrets =
            crate::load_profile_secrets(root, settings).map_err(|_| AiError::RelayUnavailable)?;
        let token = secrets.token_for(&id);
        if token.is_empty() {
            return Err(AiError::RelayUnavailable);
        }
        let client = crate::RemoteClient::new(&server.server_url, token)
            .map_err(|_| AiError::RelayUnavailable)?;
        Ok(Self::Server(Box::new(client)))
    }

    /// Discover available models.
    pub fn models(
        &self,
        profile: &Profile,
        key: &ApiKey,
        cancel: &AtomicBool,
    ) -> audiolib_ai::Result<Vec<String>> {
        match self {
            Self::Client => provider::models(profile, key, cancel),
            Self::Server(client) => client.ai_models(profile, key, cancel),
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// Generate a plan using the selected route.
    pub fn generate(
        &self,
        profile: &Profile,
        key: &ApiKey,
        intent: &str,
        layers: bool,
        guidance: &str,
        session: &str,
        cancel: &AtomicBool,
    ) -> audiolib_ai::Result<provider::Output> {
        match self {
            Self::Client => {
                provider::generate(profile, key, intent, layers, guidance, session, cancel)
            }
            Self::Server(client) => {
                client.ai_generate(profile, key, intent, layers, guidance, session, cancel)
            }
        }
    }
}

/// A single admitted request. Secrets stay inside the owning process.
pub struct Generation {
    route: AiTransport,
    profile: Profile,
    key: ApiKey,
    guidance: String,
    intent: String,
    layers: bool,
}
impl Generation {
    /// Validate all inputs and account for the attempt before releasing the profile lock.
    pub fn prepare(
        store: &mut audiolib_ai::storage::ProfileStore,
        cfg: &audiolib_core::config::AppConfig,
        intent: &str,
        layers: bool,
        month: &str,
    ) -> audiolib_ai::Result<Self> {
        let profile = store
            .selected()
            .cloned()
            .ok_or(AiError::InvalidConfig(audiolib_ai::ConfigField::Identity))?;
        profile.validate_request()?;
        audiolib_core::ai_search::validate_intent(intent).map_err(|_| AiError::Invalid)?;
        let guidance = store.generation_guidance(store.prompt().effective())?;
        audiolib_ai::config::validate_guidance(&guidance)?;
        if profile.protocol == audiolib_ai::config::Protocol::Jev {
            audiolib_ai::jev::request(&profile.model, intent, layers, &guidance)?;
        }
        let route = AiTransport::for_profile(&profile, &cfg.data_root(), &cfg.data_source)?;
        let key = store.key(&profile)?;
        store.record_request(&profile, month)?;
        Ok(Self {
            route,
            profile,
            key,
            guidance,
            intent: intent.to_owned(),
            layers,
        })
    }
    /// Profile to charge for actual token usage.
    pub fn profile_id(&self) -> &str {
        &self.profile.id
    }
    /// Block only the calling worker, observing the configured deadline and cancellation.
    pub fn execute(&self, cancel: &AtomicBool) -> audiolib_ai::Result<provider::Output> {
        self.route.generate(
            &self.profile,
            &self.key,
            &self.intent,
            self.layers,
            &self.guidance,
            &format!("audiolib-agent-{}", std::process::id()),
            cancel,
        )
    }
}
