import { Trans, useLingui } from "@lingui/react/macro";
import {
  useMutation,
  useQueries,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { platform } from "@tauri-apps/plugin-os";
import {
  AlertTriangle,
  Check,
  FolderOpen,
  Info,
  Loader2,
  Trash2,
} from "lucide-react";
import { useEffect } from "react";

import {
  commands as localSttCommands,
  type LocalModel,
} from "@hypr/plugin-local-stt";
import { commands as openerCommands } from "@hypr/plugin-opener2";
import { sonnerToast } from "@hypr/ui/components/ui/toast";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@hypr/ui/components/ui/tooltip";
import { cn } from "@hypr/utils";

import { useSttSettings } from "./context";
import { DiarizationStatus } from "./diarization-status";
import { useConnectionHealth } from "./health";
import { LocalModelLabel } from "./model-icon";
import {
  getDefaultSttSelection,
  getLanguageSupportIssue,
  resolveLiveLanguageSupportMode,
} from "./selection";
import {
  displayModelLabel,
  formatModelSize,
  type ProviderId,
  PROVIDERS,
  sttModelQueries,
} from "./shared";

import { useNotifications } from "~/contexts/notifications";
import { PersistAiSelection } from "~/settings/ai/shared/persist-selection";
import {
  getConfiguredProviderIds,
  getVisibleModelSelection,
} from "~/settings/ai/shared/selection";
import { getBaseLanguageDisplayName } from "~/settings/general/language";
import { useAiProvidersState } from "~/settings/providers";
import { useSetSettingValues } from "~/settings/queries";
import { useConfigValues } from "~/shared/config";
import {
  getTranscriptionLanguages,
  isConfiguredSttModel,
  isFmtrLocalSttModel,
  isLiveTranscriptionSupported,
  isRealtimeLocalModel,
  isSupportedLanguagesBatch,
  isSupportedLanguagesLive,
} from "~/stt/capabilities";
import {
  matchesSttModel,
  unsupportedMeetingLanguages,
} from "~/stt/model-selection";

export function SelectProviderAndModel({
  showAlerts = true,
}: {
  showAlerts?: boolean;
} = {}) {
  const { t } = useLingui();
  const { current_stt_provider, current_stt_model } = useConfigValues([
    "current_stt_provider",
    "current_stt_model",
  ] as const);
  const { providers: configuredProviders, isReady } = useConfiguredMapping();
  const { startDownload, queuedDownloads } = useSttSettings();
  const { activeDownloads } = useNotifications();
  const health = useConnectionHealth();
  const setSelection = useSetSettingValues();
  const models = configuredProviders.fmtr.models;
  const selectedSttModel = isConfiguredSttModel(
    current_stt_provider,
    current_stt_model,
  )
    ? current_stt_model
    : undefined;
  const visibleSelection = getVisibleModelSelection(
    current_stt_provider,
    selectedSttModel,
    current_stt_provider === "fmtr",
  );
  const defaultSelection =
    isReady && !visibleSelection.model
      ? getDefaultSttSelection(
          getConfiguredProviderIds(
            PROVIDERS,
            configuredProviders,
            current_stt_provider,
          ),
          configuredProviders,
          current_stt_provider,
          current_stt_model,
        )
      : null;
  const effectiveSelection = defaultSelection ?? visibleSelection;
  const selectedModel = models.find((model) =>
    matchesSttModel(model.id, effectiveSelection.model),
  );
  const primaryModel =
    selectedModel ??
    models.find((model) => !model.unsupported.length) ??
    models[0];
  const downloadInfo = activeDownloads.find(
    (download) => download.model === primaryModel?.id,
  );
  const downloadingQuery = useQuery({
    ...sttModelQueries.isDownloading(primaryModel?.id as LocalModel),
    enabled: !!primaryModel && !primaryModel.isDownloaded,
  });
  const isDownloading =
    !!primaryModel &&
    !primaryModel.isDownloaded &&
    (!!downloadInfo ||
      queuedDownloads.includes(primaryModel.id) ||
      downloadingQuery.data === true);
  const hasError = !!selectedModel?.isDownloaded && health.status === "error";
  const handleModelChange = (model: string) => {
    setSelection({ current_stt_provider: "fmtr", current_stt_model: model });
  };
  const downloadModel = (model: LocalModel) => {
    handleModelChange(model);
    startDownload(model);
  };

  return (
    <div className="flex flex-col gap-4">
      {defaultSelection ? (
        <PersistAiSelection
          key={`stt:${defaultSelection.provider}:${defaultSelection.model}`}
          type="stt"
          provider={defaultSelection.provider}
          model={defaultSelection.model}
        />
      ) : null}
      {showAlerts && !hasError && selectedModel?.isDownloaded && (
        <TranscriptionLanguageWarningToast />
      )}

      <div className="border-border flex flex-col gap-4 rounded-2xl border p-4">
        <div>
          <h3 className="text-sm font-semibold">
            <Trans>Transcription runs on your device</Trans>
          </h3>
          <p className="text-muted-foreground mt-1 text-xs">
            <Trans>Works offline after downloading a model.</Trans>
          </p>
        </div>
        {!isReady ? (
          <p className="text-muted-foreground flex items-center gap-2 text-sm">
            <Loader2 className="size-4 animate-spin" />
            <Trans>Checking transcription models…</Trans>
          </p>
        ) : primaryModel ? (
          <>
            <ModelSelectedValue model={primaryModel} />
            {primaryModel.isDownloaded && !selectedModel ? (
              <button
                type="button"
                className="bg-primary text-primary-foreground w-fit rounded-full px-4 py-2 text-sm font-medium"
                onClick={() => handleModelChange(primaryModel.id)}
              >
                <Trans>Choose a model</Trans>
              </button>
            ) : primaryModel.isDownloaded ? (
              <p role="status" className="flex items-center gap-2 text-sm">
                {hasError ? (
                  <AlertTriangle className="size-4 shrink-0" />
                ) : health.status === "pending" ? (
                  <Loader2 className="size-4 animate-spin" />
                ) : (
                  <Check className="text-brand size-4" />
                )}
                {hasError ? (
                  health.message
                ) : health.status === "pending" ? (
                  <Trans>Starting transcription…</Trans>
                ) : health.status === "success" &&
                  !primaryModel.unsupported.length ? (
                  <Trans>Downloaded and ready</Trans>
                ) : (
                  <Trans>Model downloaded</Trans>
                )}
              </p>
            ) : isDownloading ? (
              <div role="status" className="flex flex-col gap-2 text-sm">
                <span className="flex items-center gap-2">
                  <Loader2 className="size-4 animate-spin" />
                  {downloadInfo ? (
                    <Trans>
                      Downloading · {Math.round(downloadInfo.progress)}%
                    </Trans>
                  ) : (
                    <Trans>Downloading transcription model…</Trans>
                  )}
                </span>
                {downloadInfo && (
                  <progress
                    aria-label={t`Transcription model download`}
                    className="accent-brand h-2 w-full"
                    value={downloadInfo.progress}
                    max={100}
                  />
                )}
                <span className="text-muted-foreground text-xs">
                  <Trans>You can keep using Loofah while it downloads.</Trans>
                </span>
              </div>
            ) : (
              <button
                type="button"
                onClick={() => downloadModel(primaryModel.id)}
                className="bg-primary text-primary-foreground w-fit rounded-full px-4 py-2 text-sm font-medium"
              >
                <Trans>Download transcription model</Trans>
                {formatModelSize(primaryModel.sizeBytes)
                  ? ` · ${formatModelSize(primaryModel.sizeBytes)}`
                  : ""}
              </button>
            )}
          </>
        ) : (
          <p role="status" className="text-muted-foreground text-sm">
            <Trans>
              No transcription models are available for this device.
            </Trans>
          </p>
        )}
      </div>

      {models.length > 0 && (
        <details className="border-border rounded-2xl border p-4">
          <summary className="cursor-pointer text-sm font-medium">
            <Trans>Choose another model</Trans>
          </summary>
          <div className="mt-4">
            <p className="text-muted-foreground mb-3 text-xs">
              <Trans>
                Models marked Live support transcription while recording. Choose
                when to transcribe below.
              </Trans>
            </p>
            <ul
              aria-label={t`Transcription model`}
              className="flex flex-col gap-1"
            >
              {models.map((model) => (
                <ModelSelectItem
                  key={model.id}
                  model={model}
                  selected={model === selectedModel}
                  onSelect={() => handleModelChange(model.id)}
                  onDownload={() => downloadModel(model.id)}
                />
              ))}
            </ul>
          </div>
        </details>
      )}
      <DiarizationStatus />
    </div>
  );
}

const TRANSCRIPTION_LANGUAGE_WARNING_TOAST_ID =
  "transcription-language-warning";
const dismissedTranscriptionLanguageWarningKeys = new Set<string>();

export function TranscriptionLanguageWarningToast() {
  const { i18n, t } = useLingui();
  const warning = useTranscriptionLanguageWarning();

  if (!warning || dismissedTranscriptionLanguageWarningKeys.has(warning.key)) {
    return null;
  }

  const model = warning.model;
  const unsupportedLanguages = warning.unsupportedLanguages.map((language) =>
    getBaseLanguageDisplayName(language, i18n.locale),
  );
  const description = warning.liveOnly
    ? unsupportedLanguages.length > 0
      ? t`Live transcription isn't available for ${formatLanguageList(unsupportedLanguages)}. You'll get the transcript right after the recording ends instead.`
      : t`Live transcription isn't available for this language combination. You'll get the transcript right after the recording ends instead.`
    : unsupportedLanguages.length > 0
      ? t`${model} can't transcribe ${formatLanguageList(unsupportedLanguages)}. Try another model or change your spoken languages.`
      : t`${model} can't transcribe all selected languages together. Try another model or use fewer spoken languages.`;

  return (
    <TranscriptionLanguageWarningToastLifecycle
      key={warning.key}
      warningKey={warning.key}
      description={description}
      actionLabel={t`Got it`}
      variant={warning.liveOnly ? "info" : "warning"}
    />
  );
}

function TranscriptionLanguageWarningToastLifecycle({
  warningKey,
  description,
  actionLabel,
  variant,
}: {
  warningKey: string;
  description: string;
  actionLabel: string;
  variant: "info" | "warning";
}) {
  useEffect(() => {
    const showToast =
      variant === "info" ? sonnerToast.info : sonnerToast.warning;
    showToast(description, {
      id: TRANSCRIPTION_LANGUAGE_WARNING_TOAST_ID,
      duration: Infinity,
      icon:
        variant === "info" ? (
          <Info className="text-brand size-4 shrink-0" />
        ) : (
          <AlertTriangle className="text-brand size-4 shrink-0" />
        ),
      action: {
        label: actionLabel,
        onClick: () => {
          dismissedTranscriptionLanguageWarningKeys.add(warningKey);
          clearTranscriptionLanguageWarningToast();
        },
      },
    });

    return clearTranscriptionLanguageWarningToast;
  }, [warningKey, description, actionLabel, variant]);

  return null;
}

function clearTranscriptionLanguageWarningToast() {
  sonnerToast.dismiss(TRANSCRIPTION_LANGUAGE_WARNING_TOAST_ID);
}

function useTranscriptionLanguageWarning() {
  const {
    current_stt_provider,
    current_stt_model,
    meeting_languages,
    transcription_timing,
  } = useConfigValues([
    "current_stt_provider",
    "current_stt_model",
    "meeting_languages",
    "transcription_timing",
  ] as const);
  const health = useConnectionHealth();
  const languages = getTranscriptionLanguages(meeting_languages);
  const supportedModels = useQuery(sttModelQueries.supportedModels());

  const selectedSttModel = isConfiguredSttModel(
    current_stt_provider,
    current_stt_model,
  )
    ? current_stt_model
    : undefined;
  const isConfigured = !!(current_stt_provider && selectedSttModel);
  const isOnDeviceModel = isFmtrLocalSttModel(
    current_stt_provider,
    selectedSttModel,
  );
  const useLiveOnDeviceModel =
    isOnDeviceModel && isRealtimeLocalModel(selectedSttModel);
  const hasError = isConfigured && health.status === "error";
  const liveSupport = useQuery({
    queryKey: ["stt-live-support", current_stt_provider, selectedSttModel],
    queryFn: () =>
      isLiveTranscriptionSupported(current_stt_provider, selectedSttModel),
    enabled: isConfigured,
  });
  const useLiveMode =
    transcription_timing !== "batch" &&
    resolveLiveLanguageSupportMode({
      isOnDeviceModel,
      useLiveOnDeviceModel,
      liveSupported: liveSupport.data,
    });

  const languageSupportIssue = useQuery({
    queryKey: [
      "stt-language-support",
      current_stt_provider,
      selectedSttModel,
      useLiveMode,
      languages,
    ],
    queryFn: async () => {
      const isSupportedLive = (languages: readonly string[]) =>
        isSupportedLanguagesLive(
          current_stt_provider!,
          selectedSttModel ?? null,
          languages,
        );
      const isSupportedBatch = (languages: readonly string[]) =>
        isSupportedLanguagesBatch(
          current_stt_provider!,
          selectedSttModel ?? null,
          languages,
        );

      if (!useLiveMode) {
        const issue = await getLanguageSupportIssue(
          languages,
          isSupportedBatch,
        );
        return issue && { ...issue, liveOnly: false };
      }

      const liveIssue = await getLanguageSupportIssue(
        languages,
        isSupportedLive,
      );
      if (!liveIssue) {
        return null;
      }

      // Check the selected model's file transcription support as well;
      // a timing limitation is different from an unsupported language.
      const batchIssue = await getLanguageSupportIssue(
        languages,
        isSupportedBatch,
      );
      return batchIssue
        ? { ...batchIssue, liveOnly: false }
        : { ...liveIssue, liveOnly: true };
    },
    enabled:
      isConfigured && liveSupport.data !== undefined && languages.length > 0,
  });

  if (
    !isConfigured ||
    !selectedSttModel ||
    !languageSupportIssue.data ||
    hasError
  ) {
    return null;
  }

  return {
    key: [
      current_stt_provider,
      selectedSttModel,
      languageSupportIssue.data.liveOnly ? "live" : "batch",
      ...languages,
    ].join(":"),
    model:
      supportedModels.data?.find((model) =>
        matchesSttModel(model.key, selectedSttModel),
      )?.display_name ?? selectedSttModel,
    unsupportedLanguages: languageSupportIssue.data.unsupportedLanguages,
    liveOnly: languageSupportIssue.data.liveOnly,
  };
}

function formatLanguageList(languages: string[]) {
  const visibleLanguages = languages.slice(0, 3);
  const remainingCount = languages.length - visibleLanguages.length;

  if (remainingCount > 0) {
    visibleLanguages.push(`${remainingCount} more`);
  }

  return visibleLanguages.join(", ");
}

type ModelEntry = {
  id: LocalModel;
  isDownloaded: boolean;
  displayName?: string;
  unsupported: string[];
  sizeBytes?: number | null;
  mode?: "realtime" | "batch";
};

// STT has a single, always-eligible provider ("fmtr", on-device only):
// there is no per-provider config/eligibility to compute anymore, just the
// locally discovered Soniqo models.
function useConfiguredMapping(): {
  providers: Record<
    ProviderId,
    {
      configured: boolean;
      models: ModelEntry[];
    }
  >;
  isReady: boolean;
} {
  const { isReady } = useAiProvidersState("stt");

  const supportedModels = useQuery(sttModelQueries.supportedModels());

  const { meeting_languages } = useConfigValues(["meeting_languages"] as const);
  const languages = getTranscriptionLanguages(meeting_languages);
  const selectableModels = supportedModels.data ?? [];

  const downloadedModels = useQueries({
    queries: selectableModels.map((m) => sttModelQueries.isDownloaded(m.key)),
  });

  const models: ModelEntry[] = selectableModels.map((model, i) => ({
    id: model.key,
    isDownloaded: downloadedModels[i]?.data ?? false,
    displayName: model.display_name,
    sizeBytes: model.size_bytes,
    unsupported: unsupportedMeetingLanguages(
      model.supported_languages,
      languages,
    ),
    mode: isRealtimeLocalModel(model.key) ? "realtime" : "batch",
  }));

  return {
    providers: { fmtr: { configured: true, models } },
    isReady:
      isReady &&
      !supportedModels.isPending &&
      !downloadedModels.some((query) => query.isPending),
  };
}

function ModelSelectItem({
  model,
  selected,
  onSelect,
  onDownload,
}: {
  model: ModelEntry;
  selected: boolean;
  onSelect: () => void;
  onDownload: () => void;
}) {
  const { t } = useLingui();
  const { activeDownloads } = useNotifications();
  const { queuedDownloads } = useSttSettings();
  const downloadInfo = activeDownloads.find((d) => d.model === model.id);
  const isDownloading =
    !model.isDownloaded &&
    (!!downloadInfo || queuedDownloads.includes(model.id));

  return (
    <li
      className={cn([
        "flex items-center gap-1 rounded-xl px-2",
        selected ? "bg-muted" : "hover:bg-accent focus-within:bg-accent",
      ])}
    >
      <button
        type="button"
        title={model.isDownloaded ? t`Choose a model` : undefined}
        aria-pressed={model.isDownloaded ? selected : undefined}
        disabled={isDownloading}
        onClick={model.isDownloaded ? onSelect : onDownload}
        className="flex min-w-0 flex-1 flex-wrap items-center justify-between gap-2 rounded-lg py-2 text-left text-sm disabled:cursor-wait"
      >
        <ModelSelectedValue model={model} />
        {model.isDownloaded ? (
          selected && <Check className="text-brand size-4" />
        ) : isDownloading ? (
          <span className="text-muted-foreground flex items-center gap-1 text-xs">
            <Loader2 className="size-3 animate-spin" />
            {downloadInfo ? (
              <span>{Math.round(downloadInfo.progress)}%</span>
            ) : (
              <Trans>Starting</Trans>
            )}
          </span>
        ) : (
          <span className="flex shrink-0 items-center gap-2 text-xs">
            <span className="text-muted-foreground tabular-nums">
              {formatModelSize(model.sizeBytes)}
            </span>
            <span className="bg-card rounded-full border px-2 py-1 font-medium">
              <Trans>Download</Trans>
            </span>
          </span>
        )}
      </button>
      {model.isDownloaded && <LocalModelActions model={model.id} />}
    </li>
  );
}

function ModelSelectedValue({ model: entry }: { model: ModelEntry }) {
  const { i18n, t } = useLingui();
  const model = displayModelLabel(entry.id, entry.displayName);
  const unsupportedLanguages = entry.unsupported.map((language) =>
    getBaseLanguageDisplayName(language, i18n.locale),
  );
  const warning = unsupportedLanguages.length
    ? t`${model} can't transcribe ${formatLanguageList(unsupportedLanguages)}. Try another model or change your spoken languages.`
    : null;
  return (
    <span className="flex min-w-0 flex-wrap items-center gap-2">
      <LocalModelLabel
        model={entry.id}
        label={model}
        title={model}
        labelClassName="whitespace-normal"
      />
      {warning ? (
        <span
          className="flex items-center gap-1 text-xs text-amber-800 dark:text-amber-200"
          title={warning}
        >
          <AlertTriangle className="size-3.5 shrink-0" aria-hidden="true" />
          <span aria-hidden="true">
            {formatLanguageList(unsupportedLanguages)}
          </span>
          <span className="sr-only">{warning}</span>
        </span>
      ) : (
        <ModelModeBadge mode={entry.mode} />
      )}
    </span>
  );
}

function ModelModeBadge({ mode }: { mode?: ModelEntry["mode"] }) {
  if (!mode) {
    return null;
  }

  const isRealtime = mode === "realtime";

  return (
    <Tooltip delayDuration={100}>
      <TooltipTrigger asChild>
        <span
          className={cn([
            "shrink-0 cursor-help rounded-md px-1.5 py-0.5 text-[11px] font-medium",
            isRealtime
              ? "bg-recording/10 text-red-800 dark:text-red-300"
              : "bg-muted text-muted-foreground",
          ])}
        >
          {isRealtime ? <Trans>Live</Trans> : <Trans>After recording</Trans>}
        </span>
      </TooltipTrigger>
      <TooltipContent side="top" className="max-w-64 text-xs">
        {isRealtime ? (
          <Trans>Can transcribe while the meeting is happening.</Trans>
        ) : (
          <Trans>
            Runs after the recording finishes, not during the meeting.
          </Trans>
        )}
      </TooltipContent>
    </Tooltip>
  );
}

function LocalModelActions({ model }: { model: LocalModel }) {
  const { t } = useLingui();
  const queryClient = useQueryClient();

  const handleOpen = () => {
    const resultPromise =
      String(model).startsWith("soniqo-") || String(model).startsWith("onnx-")
        ? localSttCommands.soniqoModelDir(model)
        : localSttCommands.modelsDir();

    void resultPromise.then((result) => {
      if (result.status === "ok") {
        void openerCommands.openPath(result.data, null);
      }
    });
  };

  const deleteModel = useMutation({
    mutationFn: () => localSttCommands.deleteModel(model),
    onSuccess: (result) => {
      if (result.status === "ok") {
        void queryClient.invalidateQueries({
          queryKey: sttModelQueries.isDownloaded(model).queryKey,
        });
      }
    },
  });

  const handleDelete = () => {
    if (deleteModel.isPending) {
      return;
    }
    deleteModel.mutate();
  };

  return (
    <div className="flex shrink-0 items-center gap-1">
      <button
        type="button"
        aria-label={
          platform() === "windows"
            ? t`Show in File Explorer`
            : t`Show in Finder`
        }
        className={cn([
          "flex size-6 items-center justify-center rounded-full",
          "text-muted-foreground hover:text-foreground",
        ])}
        onClick={handleOpen}
      >
        <FolderOpen className="size-3.5" />
      </button>
      <button
        type="button"
        aria-label={t`Delete model`}
        disabled={deleteModel.isPending}
        className={cn([
          "flex size-6 items-center justify-center rounded-full",
          "text-destructive hover:text-destructive/80",
          "disabled:opacity-70",
        ])}
        onClick={handleDelete}
      >
        {deleteModel.isPending ? (
          <Loader2 className="size-3.5 animate-spin" />
        ) : (
          <Trash2 className="size-3.5" />
        )}
      </button>
    </div>
  );
}
