mod batch;
mod error;
mod events;
mod runtime;
mod subtitle;

pub use batch::transcript;
pub use batch::{
    BatchParams, BatchProvider, BatchRunMode, BatchRunOutput, expects_progressive_batch, run_batch,
    run_dictation_batch,
};
pub use error::*;
pub use events::*;
pub use runtime::*;
pub use subtitle::*;

use std::str::FromStr;

use owhisper_client::AdapterKind;

pub fn is_supported_languages_live(
    provider: &str,
    model: Option<&str>,
    languages: &[hypr_language::Language],
) -> std::result::Result<bool, String> {
    if provider == "whispercpp"
        || (provider == "fmtr"
            && model.is_some_and(|model| {
                model
                    .parse::<hypr_whisper_local_model::WhisperModel>()
                    .is_ok()
            }))
    {
        return is_supported_languages_batch(provider, model, languages);
    }

    if provider == "custom" {
        return Ok(true);
    }

    if provider == "soniqo" {
        let model = model
            .ok_or_else(|| "missing_model: soniqo".to_string())?
            .parse::<hypr_transcribe_soniqo::SoniqoModel>()
            .map_err(|e| e.to_string())?;

        return Ok(model.supports_live_on_current_platform() && model.supports_languages(languages));
    }

    if provider == "fmtr"
        && let Some(model) = model
        && model != "cloud"
    {
        if let Ok(model) = model.parse::<hypr_transcribe_soniqo::SoniqoModel>() {
            return Ok(
                model.supports_live_on_current_platform() && model.supports_languages(languages)
            );
        }

        return Ok(false);
    }

    let adapter_kind =
        AdapterKind::from_str(provider).map_err(|_| format!("unknown_provider: {}", provider))?;

    Ok(adapter_kind.is_supported_languages_live(languages, model))
}

pub fn is_supported_languages_batch(
    provider: &str,
    model: Option<&str>,
    languages: &[hypr_language::Language],
) -> std::result::Result<bool, String> {
    if matches!(provider, "whispercpp" | "fmtr")
        && let Some(model) =
            model.and_then(|model| model.parse::<hypr_whisper_local_model::WhisperModel>().ok())
    {
        let supported = model.supported_languages();
        return Ok(languages.iter().all(|language| {
            supported
                .iter()
                .any(|candidate| candidate.iso639() == language.iso639())
        }));
    }

    if provider == "whispercpp" {
        return Err(format!(
            "unknown_whisper_model: {}",
            model.unwrap_or_default()
        ));
    }

    if provider == "custom" {
        return Ok(true);
    }

    if provider == "soniqo" {
        let model = model
            .ok_or_else(|| "missing_model: soniqo".to_string())?
            .parse::<hypr_transcribe_soniqo::SoniqoModel>()
            .map_err(|e| e.to_string())?;

        return Ok(model.supports_languages(languages));
    }

    if provider == "fmtr" {
        if let Some(model) =
            model.and_then(|model| model.parse::<hypr_transcribe_soniqo::SoniqoModel>().ok())
        {
            return Ok(model.supports_languages(languages));
        }

        return Ok(model == Some("cloud"));
    }

    let adapter_kind =
        AdapterKind::from_str(provider).map_err(|_| format!("unknown_provider: {}", provider))?;

    Ok(adapter_kind.is_supported_languages_batch(languages, model))
}

pub fn suggest_providers_for_languages_batch(languages: &[hypr_language::Language]) -> Vec<String> {
    let all_providers = [
        AdapterKind::Soniox,
        AdapterKind::Fireworks,
        AdapterKind::Deepgram,
        AdapterKind::AssemblyAI,
        AdapterKind::OpenAI,
        AdapterKind::Gladia,
        AdapterKind::ElevenLabs,
        AdapterKind::DashScope,
        AdapterKind::Mistral,
    ];

    let mut with_support: Vec<_> = all_providers
        .iter()
        .map(|kind| {
            let support = kind.language_support_batch(languages, None);
            (*kind, support)
        })
        .filter(|(_, support)| support.is_supported())
        .collect();

    with_support.sort_by(|(_, s1), (_, s2)| s2.cmp(s1));

    with_support
        .into_iter()
        .map(|(kind, _)| format!("{:?}", kind).to_lowercase())
        .collect()
}

pub fn list_documented_language_codes_batch() -> Vec<String> {
    owhisper_client::documented_language_codes_batch()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nemotron_supports_multilingual_live_and_batch() {
        let languages = ["nl-BE".parse().unwrap(), "en-GB".parse().unwrap()];
        let model = Some("soniqo-nemotron-3.5-streaming");
        for provider in ["fmtr", "soniqo"] {
            assert_eq!(
                is_supported_languages_live(provider, model, &languages).unwrap(),
                cfg!(all(target_os = "macos", target_arch = "aarch64"))
            );
            assert!(is_supported_languages_batch(provider, model, &languages).unwrap());
            assert!(
                !is_supported_languages_live(provider, model, &["el".parse().unwrap()]).unwrap()
            );
            assert!(
                !is_supported_languages_batch(provider, model, &["el".parse().unwrap()]).unwrap()
            );
        }
    }

    #[test]
    fn retired_providers_and_models_are_ineligible() {
        for provider in ["am", "argmax"] {
            assert!(is_supported_languages_live(provider, None, &[]).is_err());
            assert!(is_supported_languages_batch(provider, None, &[]).is_err());
        }
        for model in [
            "am-parakeet-v2",
            "am-parakeet-v3",
            "am-whisper-large-v3",
            "soniqo-qwen3-small",
            "soniqo-qwen3-large",
            "aufklarer/Qwen3-ASR-0.6B-MLX-4bit",
            "aufklarer/Qwen3-ASR-1.7B-MLX-8bit",
        ] {
            assert!(!is_supported_languages_live("fmtr", Some(model), &[]).unwrap());
            assert!(!is_supported_languages_batch("fmtr", Some(model), &[]).unwrap());
            assert!(is_supported_languages_batch("soniqo", Some(model), &[]).is_err());
        }
    }

    #[test]
    fn whisper_large_v3_supports_mixed_languages_live_and_after_recording() {
        let languages = vec!["nl-BE".parse().unwrap(), "en".parse().unwrap()];
        for provider in ["fmtr", "whispercpp"] {
            assert!(
                is_supported_languages_batch(provider, Some("whisper-large-v3"), &languages)
                    .unwrap()
            );
            assert!(
                is_supported_languages_live(provider, Some("whisper-large-v3"), &languages)
                    .unwrap()
            );
        }
    }

    #[test]
    fn whisper_variants_respect_language_coverage_live_and_after_recording() {
        let english = vec!["en-GB".parse().unwrap()];
        let mixed = vec!["nl-BE".parse().unwrap(), "en".parse().unwrap()];
        for provider in ["fmtr", "whispercpp"] {
            for (model, multilingual) in [
                ("whisper-large-v3", true),
                ("QuantizedLargeTurbo", true),
                ("QuantizedMedium", true),
                ("QuantizedMediumEn", false),
                ("QuantizedSmall", true),
                ("QuantizedSmallEn", false),
                ("QuantizedBase", true),
                ("QuantizedBaseEn", false),
                ("QuantizedTiny", true),
                ("QuantizedTinyEn", false),
            ] {
                assert!(is_supported_languages_batch(provider, Some(model), &english).unwrap());
                assert_eq!(
                    is_supported_languages_batch(provider, Some(model), &mixed).unwrap(),
                    multilingual,
                    "{provider}: {model}"
                );
                assert!(is_supported_languages_live(provider, Some(model), &english).unwrap());
                assert_eq!(
                    is_supported_languages_live(provider, Some(model), &mixed).unwrap(),
                    multilingual,
                    "{provider}: {model}"
                );
            }
        }
    }

    #[test]
    fn batch_language_support_preserves_the_selected_soniqo_model() {
        for provider in ["fmtr", "soniqo"] {
            assert!(
                !is_supported_languages_batch(
                    provider,
                    Some("soniqo-parakeet-streaming"),
                    &["nl".parse().unwrap()]
                )
                .unwrap()
            );
            assert!(
                is_supported_languages_batch(
                    provider,
                    Some("soniqo-parakeet-streaming"),
                    &["en".parse().unwrap()]
                )
                .unwrap()
            );
            assert!(
                is_supported_languages_batch(
                    provider,
                    Some("soniqo-parakeet-batch"),
                    &["nl".parse().unwrap()]
                )
                .unwrap()
            );
        }
    }

    #[test]
    fn soniqo_batch_accepts_documented_european_languages_for_parakeet() {
        let languages = vec!["fr".parse().unwrap()];

        assert_eq!(
            is_supported_languages_batch("soniqo", Some("soniqo-parakeet-batch"), &languages)
                .unwrap(),
            true
        );
    }

    #[test]
    fn fmtr_soniqo_batch_rejects_unsupported_parakeet_languages() {
        let languages = vec!["ko".parse().unwrap()];

        assert_eq!(
            is_supported_languages_batch("fmtr", Some("soniqo-parakeet-batch"), &languages)
                .unwrap(),
            false
        );
    }

    #[test]
    fn soniqo_batch_accepts_non_english_for_multilingual_models() {
        let languages = vec!["fr".parse().unwrap()];

        assert!(
            is_supported_languages_batch("soniqo", Some("soniqo-omnilingual"), &languages).unwrap()
        );
    }

    #[test]
    fn fmtr_non_soniqo_batch_keeps_existing_language_support() {
        let languages = vec!["fr".parse().unwrap()];

        assert!(is_supported_languages_batch("fmtr", Some("cloud"), &languages).unwrap());
    }

    #[test]
    fn fmtr_soniqo_live_rejects_unsupported_parakeet_languages() {
        let languages = vec!["ko".parse().unwrap()];

        assert_eq!(
            is_supported_languages_live("fmtr", Some("soniqo-parakeet-streaming"), &languages)
                .unwrap(),
            false
        );
    }

    #[test]
    fn fmtr_soniqo_live_respects_platform_support() {
        let languages = vec!["en".parse().unwrap()];
        let expected = cfg!(any(
            all(target_os = "macos", target_arch = "aarch64"),
            all(
                target_os = "windows",
                any(target_arch = "x86_64", target_arch = "aarch64")
            )
        ));

        assert_eq!(
            is_supported_languages_live("fmtr", Some("soniqo-parakeet-streaming"), &languages)
                .unwrap(),
            expected
        );
    }

    #[test]
    fn fmtr_soniqo_streaming_rejects_non_english_in_both_modes() {
        let languages = vec!["nl".parse().unwrap()];

        assert_eq!(
            is_supported_languages_live("fmtr", Some("soniqo-parakeet-streaming"), &languages)
                .unwrap(),
            false
        );
        assert!(
            !is_supported_languages_batch("fmtr", Some("soniqo-parakeet-streaming"), &languages)
                .unwrap()
        );
    }

    #[test]
    fn fmtr_cloud_live_keeps_existing_language_support() {
        let languages = vec!["ko".parse().unwrap()];

        assert!(is_supported_languages_live("fmtr", Some("cloud"), &languages).unwrap());
    }
}
