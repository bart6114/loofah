import type { ListModelsResult, ModelMetadata } from "./list-common";
import { DEFAULT_RESULT } from "./list-common";

export const CLOUDFLARE_WORKERS_AI_MODELS = [
  "@cf/deepseek-ai/deepseek-v4.1-flash-1214",
  "@cf/qwen/qwen3.8-27b",
  "@cf/thinkingmachines/inkling-2-small",
  "@cf/zai-org/glm-5.3",
  "@cf/zai-org/glm-4.7-flash",
  "@cf/openai/gpt-oss-120b",
  "@cf/meta/llama-4-scout-17b-16e-instruct",
  "@cf/google/gemma-4-26b-a4b-it",
  "@cf/openai/gpt-oss-20b",
  "@cf/mistralai/mistral-small-3.1-24b-instruct",
  "@cf/meta/llama-3.3-70b-instruct-fp8-fast",
] as const;

const VISION_MODELS = new Set<string>([
  "@cf/deepseek-ai/deepseek-v4.1-flash-1214",
  "@cf/qwen/qwen3.8-27b",
  "@cf/thinkingmachines/inkling-2-small",
  "@cf/meta/llama-4-scout-17b-16e-instruct",
  "@cf/google/gemma-4-26b-a4b-it",
]);

function isCloudflareWorkersAIModel(
  model: string,
): model is (typeof CLOUDFLARE_WORKERS_AI_MODELS)[number] {
  return (CLOUDFLARE_WORKERS_AI_MODELS as readonly string[]).includes(model);
}

export function getCloudflareWorkersAIModelMetadata(
  model: string | undefined,
): ModelMetadata | undefined {
  if (!model || !isCloudflareWorkersAIModel(model)) {
    return undefined;
  }

  return {
    input_modalities: VISION_MODELS.has(model) ? ["text", "image"] : ["text"],
  };
}

export function createStaticCloudflareWorkersAIModelResult(): ListModelsResult {
  const metadata: Record<string, ModelMetadata> = {};

  for (const model of CLOUDFLARE_WORKERS_AI_MODELS) {
    metadata[model] = getCloudflareWorkersAIModelMetadata(model)!;
  }

  return {
    models: [...CLOUDFLARE_WORKERS_AI_MODELS],
    ignored: [],
    metadata,
  };
}

export async function listCloudflareWorkersAIModels(
  baseUrl: string,
  _apiKey: string,
): Promise<ListModelsResult> {
  if (!baseUrl) {
    return DEFAULT_RESULT;
  }

  return createStaticCloudflareWorkersAIModelResult();
}
