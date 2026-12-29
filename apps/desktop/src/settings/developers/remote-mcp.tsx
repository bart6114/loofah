import { useForm } from "@tanstack/react-form";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { CopyIcon, GlobeIcon, RefreshCwIcon } from "lucide-react";

import { Button } from "@hypr/ui/components/ui/button";
import { Input } from "@hypr/ui/components/ui/input";
import { sonnerToast } from "@hypr/ui/components/ui/toast";

import { commands, type RemoteMcpConfig, type Result } from "~/types/tauri.gen";

const statusKey = ["remote-mcp-status"] as const;
const connectionsKey = ["remote-mcp-connections"] as const;

function checked<T>(result: Result<T, string>) {
  if (result.status === "error") throw new Error(result.error);
  return result.data;
}

export function RemoteMcpSection() {
  const queryClient = useQueryClient();
  const status = useQuery({
    queryKey: statusKey,
    queryFn: async () => checked(await commands.remoteMcpStatus()),
    refetchInterval: (query) => (query.state.data?.running ? 10000 : false),
    retry: false,
  });
  const configure = useMutation({
    mutationFn: async (config: RemoteMcpConfig | null) =>
      checked(await commands.configureRemoteMcp(config)),
    onSettled: async () => {
      queryClient.removeQueries({ queryKey: connectionsKey });
      await queryClient.invalidateQueries({ queryKey: statusKey });
    },
  });
  const config = status.data?.config;
  const running = status.data?.running;
  const error =
    configure.error?.message ?? status.error?.message ?? status.data?.error;

  return (
    <section className="flex flex-col gap-3">
      <h2 className="text-muted-foreground text-sm font-medium">Remote MCP</h2>
      <div className="border-border bg-card divide-border divide-y overflow-hidden rounded-2xl border text-sm">
        <div className="flex items-start gap-3 p-4">
          <div className="bg-muted flex size-10 shrink-0 items-center justify-center rounded-xl">
            <GlobeIcon className="size-5" />
          </div>
          <div className="min-w-0">
            <h3 className="text-base font-medium">Connect a remote agent</h3>
            <p className="text-muted-foreground mt-1 leading-5">
              Approved clients can search your whole vault and read notes,
              summaries, tasks and full transcripts. Keep Loofah open and use a
              trusted HTTPS proxy. It can read the responses.
            </p>
          </div>
        </div>
        {status.data && !config && (
          <EnableRemoteMcp
            pending={configure.isPending}
            onEnable={configure.mutate}
          />
        )}
        {config && (
          <div className="flex flex-col gap-3 p-4">
            <span className="text-muted-foreground">
              {running ? "Listening on" : "Stopped at"} {config.listen}
            </span>
            <div className="flex items-center justify-between gap-2">
              <code className="min-w-0 text-xs break-all">
                {config.publicUrl}/mcp
              </code>
              <Button
                variant="outline"
                size="sm"
                disabled={!running}
                onClick={() => {
                  void navigator.clipboard
                    .writeText(config.publicUrl + "/mcp")
                    .then(
                      () => sonnerToast.success("MCP URL copied"),
                      () => sonnerToast.error("Could not copy the MCP URL"),
                    );
                }}
              >
                <CopyIcon className="size-3.5" />
                Copy URL
              </Button>
            </div>
            <Button
              className="self-start"
              variant="outline"
              size="sm"
              disabled={configure.isPending}
              onClick={() => configure.mutate(null)}
            >
              Disable and revoke all connections
            </Button>
          </div>
        )}
        {error && (
          <p role="alert" className="text-destructive p-4">
            {error}
          </p>
        )}
        {running && (
          <>
            <ApproveConnection />
            <Connections />
          </>
        )}
      </div>
    </section>
  );
}

function EnableRemoteMcp({
  pending,
  onEnable,
}: {
  pending: boolean;
  onEnable: (config: RemoteMcpConfig) => void;
}) {
  const form = useForm({
    defaultValues: { publicUrl: "", listen: "127.0.0.1:8787" },
    onSubmit: ({ value }) => onEnable(value),
  });
  return (
    <form
      className="flex flex-col gap-3 p-4"
      onSubmit={(event) => {
        event.preventDefault();
        void form.handleSubmit();
      }}
    >
      <div className="grid gap-3 sm:grid-cols-[minmax(0,1fr)_12rem]">
        <form.Field name="publicUrl">
          {(field) => (
            <label className="flex flex-col gap-1.5">
              Public HTTPS origin
              <Input
                value={field.state.value}
                type="url"
                required
                placeholder="https://loofah.example.com"
                onChange={(event) => field.handleChange(event.target.value)}
              />
            </label>
          )}
        </form.Field>
        <form.Field name="listen">
          {(field) => (
            <label className="flex flex-col gap-1.5">
              Loopback address
              <Input
                value={field.state.value}
                required
                onChange={(event) => field.handleChange(event.target.value)}
              />
            </label>
          )}
        </form.Field>
      </div>
      <Button className="self-start" size="sm" type="submit" disabled={pending}>
        {pending ? "Starting…" : "Enable remote MCP"}
      </Button>
    </form>
  );
}

function ApproveConnection() {
  const queryClient = useQueryClient();
  const inspect = useMutation({
    mutationFn: async (code: string) =>
      checked(await commands.inspectRemoteMcp(code)),
  });
  const approve = useMutation({
    mutationFn: async (code: string) =>
      checked(await commands.approveRemoteMcp(code)),
    onSuccess: () => {
      form.reset();
      inspect.reset();
      sonnerToast.success(
        "Approved. Return to your browser to finish connecting.",
      );
      void queryClient.invalidateQueries({ queryKey: connectionsKey });
    },
  });
  const form = useForm({
    defaultValues: { code: "" },
    onSubmit: ({ value }) => {
      approve.reset();
      inspect.mutate(value.code.trim().toUpperCase());
    },
  });
  const error = inspect.error ?? approve.error;
  return (
    <div className="flex flex-col gap-3 p-4">
      <h3 className="font-medium">Approve a connection</h3>
      {inspect.data ? (
        <div className="bg-muted flex flex-col gap-2 rounded-xl p-3">
          <p>
            Only approve a connection you started yourself. Check the redirect
            address. Clients can choose their own names.
          </p>
          <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
            <dt>Client</dt>
            <dd className="break-all">
              <bdi>{inspect.data.client}</bdi>
            </dd>
            <dt>Redirect</dt>
            <dd className="break-all">
              <bdi>{inspect.data.redirect_uri}</bdi>
            </dd>
            <dt>Server</dt>
            <dd className="break-all">{inspect.data.origin}</dd>
            <dt>Vault</dt>
            <dd className="break-all">{inspect.data.vault}</dd>
          </dl>
          <div className="mt-1 flex gap-2">
            <Button
              size="sm"
              disabled={approve.isPending}
              onClick={() => approve.mutate(inspect.variables)}
            >
              Approve read access
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={approve.isPending}
              onClick={() => {
                form.reset();
                inspect.reset();
                approve.reset();
              }}
            >
              Cancel
            </Button>
          </div>
        </div>
      ) : (
        <form
          className="flex items-end gap-3"
          onSubmit={(event) => {
            event.preventDefault();
            void form.handleSubmit();
          }}
        >
          <form.Field name="code">
            {(field) => (
              <label className="flex min-w-0 flex-col gap-1.5">
                Code from your browser
                <Input
                  value={field.state.value}
                  className="font-mono uppercase"
                  required
                  autoComplete="off"
                  disabled={inspect.isPending}
                  onChange={(event) => field.handleChange(event.target.value)}
                />
              </label>
            )}
          </form.Field>
          <Button variant="outline" type="submit" disabled={inspect.isPending}>
            Review
          </Button>
        </form>
      )}
      {error && (
        <p role="alert" className="text-destructive">
          {error.message}
        </p>
      )}
    </div>
  );
}

function Connections() {
  const queryClient = useQueryClient();
  const connections = useQuery({
    queryKey: connectionsKey,
    queryFn: async () => checked(await commands.remoteMcpConnections()),
    retry: false,
  });
  const revoke = useMutation({
    mutationFn: async (id: string) =>
      checked(await commands.revokeRemoteMcp(id)),
    onSuccess: () =>
      queryClient.invalidateQueries({ queryKey: connectionsKey }),
  });
  const error = connections.error ?? revoke.error;
  return (
    <div className="flex flex-col gap-3 p-4">
      <div className="flex items-center justify-between">
        <h3 className="font-medium">Connected clients</h3>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => void connections.refetch()}
          disabled={connections.isFetching}
        >
          <RefreshCwIcon className="size-3.5" />
          Refresh
        </Button>
      </div>
      {connections.data?.length === 0 && (
        <p className="text-muted-foreground">No connected clients.</p>
      )}
      {connections.data?.map((connection) => (
        <div
          key={connection.id}
          className="flex items-center justify-between gap-3"
        >
          <div className="min-w-0 break-all">
            <bdi>{connection.client}</bdi>
            <p className="text-muted-foreground text-xs">
              <bdi>{connection.redirect_uri}</bdi>
            </p>
          </div>
          <Button
            variant="outline"
            size="sm"
            disabled={revoke.isPending}
            onClick={() => revoke.mutate(connection.id)}
          >
            Revoke
          </Button>
        </div>
      ))}
      {error && (
        <p role="alert" className="text-destructive">
          {error.message}
        </p>
      )}
    </div>
  );
}
