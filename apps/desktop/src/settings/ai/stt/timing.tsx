import { Trans } from "@lingui/react/macro";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useId } from "react";

import { cn } from "@hypr/utils";

import { sttModelQueries } from "./shared";

import { setSettingValues } from "~/settings/queries";
import { useConfigValues } from "~/shared/config";
import {
  getOnDeviceTranscriptionMode,
  getTranscriptionLanguages,
  isFmtrLocalSttModel,
  isRealtimeLocalModel,
} from "~/stt/capabilities";
import {
  matchesSttModel,
  unsupportedMeetingLanguages,
} from "~/stt/model-selection";

export function TranscriptionTiming() {
  const config = useConfigValues([
    "current_stt_provider",
    "current_stt_model",
    "transcription_timing",
    "meeting_languages",
  ] as const);
  const save = useMutation({ mutationFn: setSettingValues });
  const groupId = useId();
  const languages = getTranscriptionLanguages(config.meeting_languages);
  const configured = isFmtrLocalSttModel(
    config.current_stt_provider,
    config.current_stt_model,
  );
  const models = useQuery(sttModelQueries.supportedModels());
  const selected = models.data?.find((model) =>
    matchesSttModel(model.key, config.current_stt_model),
  );
  const available = configured && (!models.data || !!selected);
  const liveModel = available && isRealtimeLocalModel(config.current_stt_model);
  const supportsMode =
    available &&
    getOnDeviceTranscriptionMode(config.current_stt_model, languages) ===
      "live";
  const canStream =
    supportsMode &&
    !unsupportedMeetingLanguages(selected?.supported_languages, languages)
      .length;
  const timing =
    liveModel && config.transcription_timing !== "batch" ? "live" : "batch";

  return (
    <fieldset className="flex flex-col gap-3" disabled={save.isPending}>
      <legend className="mb-3 text-sm font-medium">
        <Trans>Transcription timing</Trans>
      </legend>
      {(
        [
          {
            value: "live",
            title: <Trans>While recording</Trans>,
            description: <Trans>Show the transcript as you speak.</Trans>,
            disabled: !canStream,
          },
          {
            value: "batch",
            title: <Trans>After recording</Trans>,
            description: <Trans>Transcribe when the recording ends.</Trans>,
            disabled: false,
          },
        ] as const
      ).map((option) => (
        <label
          key={option.value}
          className={cn([
            "flex items-start gap-3 rounded-lg border p-3",
            timing === option.value && "border-primary",
            option.disabled
              ? "cursor-not-allowed opacity-50"
              : "cursor-pointer",
          ])}
        >
          <input
            type="radio"
            name={groupId}
            value={option.value}
            checked={timing === option.value}
            disabled={option.disabled}
            aria-describedby={`${groupId}-${option.value}${option.disabled && !supportsMode ? ` ${groupId}-unavailable` : ""}`}
            onChange={() => save.mutate({ transcription_timing: option.value })}
            onClick={() => {
              // A batch-only model checks batch without changing the saved preference.
              if (
                option.value === timing &&
                config.transcription_timing !== timing
              ) {
                save.mutate({ transcription_timing: option.value });
              }
            }}
            className="accent-primary mt-1"
          />
          <span className="flex flex-col gap-1">
            <span className="text-sm font-medium">{option.title}</span>
            <span
              id={`${groupId}-${option.value}`}
              className="text-muted-foreground text-xs"
            >
              {option.description}
            </span>
          </span>
        </label>
      ))}
      {!supportsMode && (
        <p
          id={`${groupId}-unavailable`}
          className="text-muted-foreground text-xs"
        >
          {!available ? (
            <Trans>
              Select a transcription model to check live availability.
            </Trans>
          ) : !liveModel ? (
            <Trans>This model transcribes after recording.</Trans>
          ) : (
            <Trans>
              This model supports English only. Choose another model or change
              your spoken languages to transcribe these meetings.
            </Trans>
          )}
        </p>
      )}
      {save.error && (
        <p role="alert" className="text-destructive text-sm">
          {save.error.message}
        </p>
      )}
    </fieldset>
  );
}
