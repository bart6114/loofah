import { useLingui } from "@lingui/react/macro";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { homeDir } from "@tauri-apps/api/path";
import { message, open as selectFolder } from "@tauri-apps/plugin-dialog";
import { FolderIcon } from "lucide-react";

import { commands as openerCommands } from "@hypr/plugin-opener2";
import { commands as settingsCommands } from "@hypr/plugin-settings";

import { displayPath } from "~/settings/general/storage/path-utils";
import { scheduleAutomaticRelaunch } from "~/shared/relaunch";
import { commands } from "~/types/tauri.gen";

export function FolderLocationSection({
  onContinue,
}: {
  onContinue: () => void;
}) {
  const { t } = useLingui();
  const queryClient = useQueryClient();

  const { data: home } = useQuery({ queryKey: ["home-dir"], queryFn: homeDir });
  const { data: vaultBase } = useQuery({
    queryKey: ["vault-base-path"],
    queryFn: async () => {
      const result = await settingsCommands.vaultBase();
      if (result.status === "error") {
        throw new Error(result.error);
      }
      return result.data;
    },
  });

  const handleStorageUpdate = async () => {
    const restartStatus = await scheduleAutomaticRelaunch();

    if (restartStatus === "deferred") {
      void message(
        t`The app will restart after onboarding to apply your storage changes`,
        {
          kind: "info",
          title: t`Storage Updated`,
        },
      );
    }
  };

  const changeMutation = useMutation({
    mutationFn: async (newPath: string) => {
      const copyResult = await settingsCommands.copyVault(newPath);
      if (copyResult.status === "error") {
        throw new Error(copyResult.error);
      }

      const result = await commands.switchVault(newPath);
      if (result.status === "error") {
        throw new Error(result.error);
      }
    },
    onSuccess: async () => {
      queryClient.invalidateQueries({ queryKey: ["vault-base-path"] });
      await handleStorageUpdate();
    },
  });

  const isPending = changeMutation.isPending;

  const handleChange = async () => {
    const selected = await selectFolder({
      title: t`Choose storage location`,
      directory: true,
      multiple: false,
      defaultPath: vaultBase ?? undefined,
    });

    if (selected) {
      changeMutation.mutate(selected);
    }
  };

  const handleOpenPath = () => {
    if (vaultBase) {
      openerCommands.openPath(vaultBase, null);
    }
  };

  return (
    <div className="flex flex-col gap-3">
      <div className="border-border bg-muted flex items-center gap-3 rounded-lg border px-4 py-3">
        <FolderIcon className="text-muted-foreground size-4 shrink-0" />
        <button
          onClick={handleOpenPath}
          className="text-muted-foreground min-w-0 flex-1 truncate text-left text-sm hover:underline"
        >
          {displayPath(vaultBase, home)}
        </button>
        <button
          onClick={handleChange}
          disabled={isPending}
          className="text-muted-foreground hover:text-muted-foreground shrink-0 text-sm transition-none disabled:opacity-50"
        >
          {t`Change`}
        </button>
        <button
          onClick={onContinue}
          disabled={isPending}
          className="bg-primary text-primary-foreground hover:bg-primary/90 shrink-0 rounded-full px-3 py-1 text-sm font-medium duration-150 hover:scale-[1.01] active:scale-[0.99] disabled:opacity-50"
        >
          {t`Confirm`}
        </button>
      </div>
    </div>
  );
}
