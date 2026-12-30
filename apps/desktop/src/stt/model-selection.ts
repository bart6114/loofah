type ModelEntry = {
  id: string;
  isDownloaded?: boolean;
  unsupported?: readonly string[];
};

type PreferredProviderModelOptions = {
  allowSavedModelWithoutChoices?: boolean;
  keepUnavailableSavedModel?: boolean;
};

// STT is on-device only: there are no external/hosted provider models left to
// default to or migrate aliases for.
export function getDefaultSttModel(_provider?: string | null) {
  return undefined;
}

export function getPreferredProviderModel(
  savedModel: string | undefined,
  models: ModelEntry[],
  options?: PreferredProviderModelOptions,
) {
  const platformChoice = models.find((model) =>
    matchesSttModel(model.id, savedModel),
  );
  if (
    platformChoice &&
    (options?.keepUnavailableSavedModel ||
      platformChoice.isDownloaded !== false)
  ) {
    return platformChoice.id;
  }

  const available = models.find(
    (model) => model.isDownloaded !== false && !model.unsupported?.length,
  );
  if (available) return available.id;

  if (options?.allowSavedModelWithoutChoices) {
    return savedModel ?? "";
  }

  return "";
}

export function matchesSttModel(id: string, saved?: string | null) {
  const parakeetPrefix = /^(soniqo|onnx)-parakeet-/;
  return (
    id === saved ||
    id.replace(parakeetPrefix, "parakeet-") ===
      saved?.replace(parakeetPrefix, "parakeet-")
  );
}

export function unsupportedMeetingLanguages(
  supported: readonly string[] | null | undefined,
  languages: readonly string[],
) {
  if (!supported) return [];
  return languages.filter(
    (code) => !supported.includes(code.split(/[-_]/)[0].toLowerCase()),
  );
}
