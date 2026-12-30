import type {
  LocalModel,
  SoniqoModel,
  WhisperModel,
} from "@hypr/plugin-local-stt";
import {
  commands as listenerCommands,
  type TranscriptionMode,
} from "@hypr/plugin-transcription";

type LiveTranscriptionConfig = {
  languages: string[];
  transcriptionMode?: TranscriptionMode;
};

// Parakeet-EOU and English-only Whisper cannot decode other languages.
const ENGLISH_LANGUAGE_CODES = new Set(["en"]);

const liveSupport = {
  "soniqo-parakeet-streaming": true,
  "soniqo-parakeet-batch": false,
  "onnx-parakeet-streaming": true,
  "onnx-parakeet-batch": false,
  "soniqo-nemotron-3.5-streaming": true,
  "soniqo-cohere-transcribe-2-nano": false,
  "soniqo-omnilingual": false,
  "whisper-large-v3": true,
  QuantizedTiny: true,
  QuantizedTinyEn: true,
  QuantizedBase: true,
  QuantizedBaseEn: true,
  QuantizedSmall: true,
  QuantizedSmallEn: true,
  QuantizedMedium: true,
  QuantizedMediumEn: true,
  QuantizedLargeTurbo: true,
} satisfies Record<SoniqoModel | WhisperModel, boolean>;

export function isSupportedLocalSttModel(
  model?: string | null,
): model is keyof typeof liveSupport {
  return (
    typeof model === "string" &&
    Object.prototype.hasOwnProperty.call(liveSupport, model)
  );
}

export function isFmtrLocalSttModel(
  provider?: string | null,
  model?: string | null,
): model is LocalModel {
  return provider === "fmtr" && isSupportedLocalSttModel(model);
}

export function isConfiguredSttModel(
  provider?: string | null,
  model?: string | null,
) {
  if (!provider || !model) {
    return false;
  }

  if (provider === "fmtr") {
    return isSupportedLocalSttModel(model);
  }

  return provider !== "am" && provider !== "argmax";
}

export function isRealtimeLocalModel(model?: string | null) {
  return isSupportedLocalSttModel(model) && liveSupport[model];
}

function baseLanguageCode(language: string) {
  return language.split(/[-_]/)[0]?.toLowerCase() ?? "";
}

export async function isSupportedLanguagesLive(
  provider: string,
  model: string | null | undefined,
  languages: readonly string[],
) {
  if (
    provider === "am" ||
    provider === "argmax" ||
    (provider === "fmtr" && !isSupportedLocalSttModel(model))
  ) {
    return false;
  }

  const result = await listenerCommands.isSupportedLanguagesLive(
    provider,
    model ?? null,
    [...languages],
  );

  return result.status === "ok" ? result.data : true;
}

export async function isSupportedLanguagesBatch(
  provider: string,
  model: string | null | undefined,
  languages: readonly string[],
) {
  if (
    provider === "am" ||
    provider === "argmax" ||
    (provider === "fmtr" && !isSupportedLocalSttModel(model))
  ) {
    return false;
  }

  const result = await listenerCommands.isSupportedLanguagesBatch(
    provider,
    model ?? null,
    [...languages],
  );

  return result.status === "ok" ? result.data : true;
}

export function getTranscriptionLanguages(
  meetingLanguages?: readonly string[] | null,
) {
  const seen = new Set<string>();
  const languages: string[] = [];

  for (const language of meetingLanguages ?? ["en"]) {
    if (!language) {
      continue;
    }

    const baseCode = baseLanguageCode(language);
    if (!baseCode || seen.has(baseCode)) {
      continue;
    }

    seen.add(baseCode);
    languages.push(language);
  }

  return languages;
}

export function getOnDeviceTranscriptionConfig(
  model: string | null | undefined,
  languages: readonly string[],
): LiveTranscriptionConfig {
  if (!isRealtimeLocalModel(model)) {
    return {
      languages: [...languages],
      transcriptionMode: "batch",
    };
  }

  // Keep every language so the backend can validate the selected model's coverage.
  const englishOnly =
    model === "soniqo-parakeet-streaming" ||
    model === "onnx-parakeet-streaming" ||
    model?.endsWith("En");
  const supportsAllLive =
    !englishOnly ||
    languages.every((language) =>
      ENGLISH_LANGUAGE_CODES.has(baseLanguageCode(language)),
    );

  return {
    languages: [...languages],
    transcriptionMode: supportsAllLive ? "live" : "batch",
  };
}

export function getOnDeviceTranscriptionMode(
  model: string | null | undefined,
  languages: readonly string[] = [],
) {
  return getOnDeviceTranscriptionConfig(model, languages).transcriptionMode;
}

export async function getLiveTranscriptionConfig({
  provider,
  model,
  languages,
  timing,
}: {
  provider?: string | null;
  model?: string | null;
  languages: readonly string[];
  timing?: string;
}): Promise<LiveTranscriptionConfig> {
  if (
    !provider ||
    (provider === "fmtr" && !isSupportedLocalSttModel(model)) ||
    timing === "batch"
  ) {
    return { languages: [...languages], transcriptionMode: "batch" };
  }

  if (isFmtrLocalSttModel(provider, model)) {
    const config = getOnDeviceTranscriptionConfig(model, languages);
    if (
      config.transcriptionMode === "live" &&
      !(await isSupportedLanguagesLive("fmtr", model, languages))
    ) {
      return { ...config, transcriptionMode: "batch" };
    }
    return config;
  }

  const config = {
    languages: [...languages],
    transcriptionMode: undefined as TranscriptionMode | undefined,
  } satisfies LiveTranscriptionConfig;

  if (languages.length <= 1) {
    return config;
  }

  if (await isSupportedLanguagesLive(provider, model, languages)) {
    return config;
  }

  const primaryLanguage = languages[0];
  if (
    primaryLanguage &&
    (await isSupportedLanguagesLive(provider, model, [primaryLanguage]))
  ) {
    return {
      ...config,
      languages: [primaryLanguage],
    };
  }

  return config;
}

export async function isLiveTranscriptionSupported(
  provider?: string | null,
  model?: string | null,
) {
  if (!isConfiguredSttModel(provider, model) || !provider || !model) {
    return false;
  }

  return isSupportedLanguagesLive(provider, model, []);
}
