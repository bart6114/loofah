#[derive(
    Debug,
    Eq,
    Hash,
    PartialEq,
    Clone,
    strum::EnumString,
    strum::Display,
    serde::Serialize,
    serde::Deserialize,
    specta::Type,
)]

pub enum WhisperModel {
    #[serde(rename = "whisper-large-v3")]
    #[strum(serialize = "whisper-large-v3")]
    LargeV3,
    #[serde(rename = "QuantizedTiny")]
    QuantizedTiny,
    #[serde(rename = "QuantizedTinyEn")]
    QuantizedTinyEn,
    #[serde(rename = "QuantizedBase")]
    QuantizedBase,
    #[serde(rename = "QuantizedBaseEn")]
    QuantizedBaseEn,
    #[serde(rename = "QuantizedSmall")]
    QuantizedSmall,
    #[serde(rename = "QuantizedSmallEn")]
    QuantizedSmallEn,
    #[serde(rename = "QuantizedMedium")]
    QuantizedMedium,
    #[serde(rename = "QuantizedMediumEn")]
    QuantizedMediumEn,
    #[serde(rename = "QuantizedLargeTurbo")]
    QuantizedLargeTurbo,
}

impl WhisperModel {
    pub fn file_name(&self) -> &str {
        match self {
            WhisperModel::LargeV3 => "ggml-large-v3.bin",
            WhisperModel::QuantizedTiny => "ggml-tiny-q8_0.bin",
            WhisperModel::QuantizedTinyEn => "ggml-tiny.en-q8_0.bin",
            WhisperModel::QuantizedBase => "ggml-base-q8_0.bin",
            WhisperModel::QuantizedBaseEn => "ggml-base.en-q8_0.bin",
            WhisperModel::QuantizedSmall => "ggml-small-q8_0.bin",
            WhisperModel::QuantizedSmallEn => "ggml-small.en-q8_0.bin",
            WhisperModel::QuantizedMedium => "ggml-medium-q8_0.bin",
            WhisperModel::QuantizedMediumEn => "ggml-medium.en-q8_0.bin",
            WhisperModel::QuantizedLargeTurbo => "ggml-large-v3-turbo-q8_0.bin",
        }
    }

    pub fn display_name(&self) -> &str {
        match self {
            WhisperModel::LargeV3 => "Whisper Large V3 (Multilingual)",
            WhisperModel::QuantizedTiny => "Whisper Tiny (Multilingual)",
            WhisperModel::QuantizedTinyEn => "Whisper Tiny (English)",
            WhisperModel::QuantizedBase => "Whisper Base (Multilingual)",
            WhisperModel::QuantizedBaseEn => "Whisper Base (English)",
            WhisperModel::QuantizedSmall => "Whisper Small (Multilingual)",
            WhisperModel::QuantizedSmallEn => "Whisper Small (English)",
            WhisperModel::QuantizedMedium => "Whisper Medium (Multilingual)",
            WhisperModel::QuantizedMediumEn => "Whisper Medium (English)",
            WhisperModel::QuantizedLargeTurbo => "Whisper Large V3 Turbo (Multilingual)",
        }
    }

    pub fn model_url(&self) -> String {
        format!(
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/{}",
            self.file_name()
        )
    }

    pub fn description(&self) -> String {
        let mb = self.model_size_bytes() as f64 / 1_000_000.0;
        if mb >= 1000.0 {
            format!("{:.1} GB", mb / 1000.0)
        } else {
            format!("{mb:.0} MB")
        }
    }

    pub fn model_size_bytes(&self) -> u64 {
        match self {
            WhisperModel::LargeV3 => 3095033483,
            WhisperModel::QuantizedTiny => 43537433,
            WhisperModel::QuantizedTinyEn => 43550795,
            WhisperModel::QuantizedBase => 81768585,
            WhisperModel::QuantizedBaseEn => 81781811,
            WhisperModel::QuantizedSmall => 264464607,
            WhisperModel::QuantizedSmallEn => 264477561,
            WhisperModel::QuantizedMedium => 823369779,
            WhisperModel::QuantizedMediumEn => 823382461,
            WhisperModel::QuantizedLargeTurbo => 874188075,
        }
    }

    pub fn checksum(&self) -> u32 {
        match self {
            WhisperModel::LargeV3 => 2408165328,
            WhisperModel::QuantizedTiny => 1235175537,
            WhisperModel::QuantizedTinyEn => 230334082,
            WhisperModel::QuantizedBase => 4019564439,
            WhisperModel::QuantizedBaseEn => 2554759952,
            WhisperModel::QuantizedSmall => 3764849512,
            WhisperModel::QuantizedSmallEn => 3958576310,
            WhisperModel::QuantizedMedium => 1620623903,
            WhisperModel::QuantizedMediumEn => 1968755764,
            WhisperModel::QuantizedLargeTurbo => 3055274469,
        }
    }

    pub fn supported_languages(&self) -> Vec<hypr_language::Language> {
        match self {
            WhisperModel::QuantizedTinyEn
            | WhisperModel::QuantizedBaseEn
            | WhisperModel::QuantizedSmallEn
            | WhisperModel::QuantizedMediumEn => vec![hypr_language::ISO639::En.into()],
            WhisperModel::LargeV3
            | WhisperModel::QuantizedTiny
            | WhisperModel::QuantizedBase
            | WhisperModel::QuantizedSmall
            | WhisperModel::QuantizedMedium
            | WhisperModel::QuantizedLargeTurbo => hypr_language::whisper_multilingual(),
        }
    }
}
