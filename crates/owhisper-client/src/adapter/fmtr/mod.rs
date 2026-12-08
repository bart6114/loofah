mod batch;
mod live;

use super::{LanguageQuality, LanguageSupport};

#[derive(Clone, Default)]
pub struct FmtrAdapter;

impl FmtrAdapter {
    pub fn language_support_live(
        languages: &[hypr_language::Language],
        model: Option<&str>,
    ) -> LanguageSupport {
        if let Some(model) =
            model.and_then(|model| model.parse::<hypr_whisper_local_model::WhisperModel>().ok())
        {
            let supported = model.supported_languages();
            return if languages.iter().all(|language| {
                supported
                    .iter()
                    .any(|candidate| candidate.iso639() == language.iso639())
            }) {
                LanguageSupport::Supported {
                    quality: LanguageQuality::NoData,
                }
            } else {
                LanguageSupport::NotSupported
            };
        }
        match soniqo_language_support(languages, model, true) {
            Some(support) => support,
            None => LanguageSupport::Supported {
                quality: LanguageQuality::NoData,
            },
        }
    }

    pub fn is_supported_languages_live(
        languages: &[hypr_language::Language],
        model: Option<&str>,
    ) -> bool {
        Self::language_support_live(languages, model).is_supported()
    }

    pub fn language_support_batch(
        languages: &[hypr_language::Language],
        model: Option<&str>,
    ) -> LanguageSupport {
        if model.is_some_and(|model| {
            model
                .parse::<hypr_whisper_local_model::WhisperModel>()
                .is_ok()
        }) {
            return Self::language_support_live(languages, model);
        }
        match soniqo_language_support(languages, model, false) {
            Some(support) => support,
            None => LanguageSupport::Supported {
                quality: LanguageQuality::NoData,
            },
        }
    }

    pub fn is_supported_languages_batch(
        languages: &[hypr_language::Language],
        model: Option<&str>,
    ) -> bool {
        Self::language_support_batch(languages, model).is_supported()
    }
}

fn soniqo_language_support(
    languages: &[hypr_language::Language],
    model: Option<&str>,
    live: bool,
) -> Option<LanguageSupport> {
    let model = model?;

    match model {
        "soniqo-parakeet-streaming" => Some(if live {
            parakeet_streaming_language_support(languages)
        } else {
            parakeet_language_support(languages)
        }),
        "soniqo-parakeet-batch" => Some(if live {
            LanguageSupport::NotSupported
        } else {
            parakeet_language_support(languages)
        }),
        "soniqo-nemotron-3.5-streaming" => Some(
            if languages
                .iter()
                .all(hypr_language::is_nemotron_3_5_language)
            {
                LanguageSupport::Supported {
                    quality: LanguageQuality::NoData,
                }
            } else {
                LanguageSupport::NotSupported
            },
        ),
        "soniqo-cohere-transcribe-2-nano" => Some(
            if !live
                && languages.iter().all(|language| {
                    hypr_language::COHERE_NANO_LANGUAGE_CODES.contains(&language.iso639_code())
                })
            {
                LanguageSupport::Supported {
                    quality: LanguageQuality::NoData,
                }
            } else {
                LanguageSupport::NotSupported
            },
        ),
        "soniqo-omnilingual" => Some(if live {
            LanguageSupport::NotSupported
        } else {
            LanguageSupport::Supported {
                quality: LanguageQuality::NoData,
            }
        }),
        "cloud" => None,
        _ => Some(LanguageSupport::NotSupported),
    }
}

fn parakeet_language_support(languages: &[hypr_language::Language]) -> LanguageSupport {
    if languages
        .iter()
        .all(hypr_language::is_parakeet_tdt_v3_language)
    {
        LanguageSupport::Supported {
            quality: LanguageQuality::NoData,
        }
    } else {
        LanguageSupport::NotSupported
    }
}

fn parakeet_streaming_language_support(languages: &[hypr_language::Language]) -> LanguageSupport {
    if languages
        .iter()
        .all(hypr_language::is_parakeet_eou_language)
    {
        LanguageSupport::Supported {
            quality: LanguageQuality::NoData,
        }
    } else {
        LanguageSupport::NotSupported
    }
}
