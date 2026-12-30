import type { LanguageModel } from "ai";

export function deterministicGenerationSettings(model: LanguageModel): {
  temperature?: number;
} {
  if (
    (typeof model !== "string" && model.provider === "chatgpt_subscription") ||
    usesDeprecatedTemperature(model)
  ) {
    return {};
  }

  return { temperature: 0 };
}

function usesDeprecatedTemperature(model: LanguageModel): boolean {
  if (typeof model === "string") {
    return false;
  }

  const modelId = "modelId" in model ? model.modelId : "";
  const normalizedModelId = modelId.toLowerCase().replace(/\./g, "-");
  const modelName = normalizedModelId.includes("/")
    ? normalizedModelId.split("/").pop()!
    : normalizedModelId;

  return (
    /^gpt-6(?:$|-)/.test(modelName) ||
    /^claude-(?:opus|sonnet|haiku|fable|mythos)-(?:4-8|5)(?:$|-)/.test(
      modelName,
    )
  );
}
