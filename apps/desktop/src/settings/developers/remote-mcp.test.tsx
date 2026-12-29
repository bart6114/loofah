import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { RemoteMcpSection } from "./remote-mcp";

const commands = vi.hoisted(() => ({
  remoteMcpStatus: vi.fn(),
  configureRemoteMcp: vi.fn(),
  inspectRemoteMcp: vi.fn(),
  approveRemoteMcp: vi.fn(),
  remoteMcpConnections: vi.fn(),
  revokeRemoteMcp: vi.fn(),
}));

vi.mock("~/types/tauri.gen", () => ({ commands }));
vi.mock("@hypr/ui/components/ui/toast", () => ({
  sonnerToast: { success: vi.fn(), error: vi.fn() },
}));

const config = {
  publicUrl: "https://notes.example.com",
  listen: "127.0.0.1:8787",
};
const ok = (data: unknown) => ({ status: "ok", data });

function mount(running = true) {
  commands.remoteMcpStatus.mockResolvedValue(
    ok({ config: running ? config : null, running, error: null }),
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RemoteMcpSection />
    </QueryClientProvider>,
  );
}

describe("Remote MCP", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    commands.remoteMcpConnections.mockResolvedValue(ok([]));
    commands.configureRemoteMcp.mockResolvedValue(ok(null));
    commands.approveRemoteMcp.mockResolvedValue(ok(null));
    commands.revokeRemoteMcp.mockResolvedValue(ok(null));
  });
  afterEach(cleanup);

  it("keeps the server off until an explicit opt-in", async () => {
    mount(false);
    fireEvent.change(await screen.findByLabelText("Public HTTPS origin"), {
      target: { value: config.publicUrl },
    });
    expect(commands.configureRemoteMcp).not.toHaveBeenCalled();
    expect(commands.remoteMcpConnections).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("Enable remote MCP"));
    await waitFor(() =>
      expect(commands.configureRemoteMcp).toHaveBeenCalledWith(config),
    );
  });

  it("shows the reviewed client, callback and vault before approval", async () => {
    commands.inspectRemoteMcp.mockResolvedValue(
      ok({
        client: "Other client",
        redirect_uri: "https://agent.example.org/return",
        origin: config.publicUrl,
        vault: "/private/notes",
      }),
    );
    mount();
    fireEvent.change(await screen.findByLabelText("Code from your browser"), {
      target: { value: " 0a123abc " },
    });
    fireEvent.click(screen.getByText("Review"));
    expect(await screen.findByText("Other client")).toBeTruthy();
    expect(screen.getByText("https://agent.example.org/return")).toBeTruthy();
    expect(screen.getByText("/private/notes")).toBeTruthy();
    expect(commands.inspectRemoteMcp).toHaveBeenCalledWith("0A123ABC");
    expect(commands.approveRemoteMcp).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("Approve read access"));
    await waitFor(() =>
      expect(commands.approveRemoteMcp).toHaveBeenCalledWith("0A123ABC"),
    );
  });

  it("cannot approve an expired request", async () => {
    commands.inspectRemoteMcp.mockResolvedValue({
      status: "error",
      error: "Expired",
    });
    mount();
    fireEvent.change(await screen.findByLabelText("Code from your browser"), {
      target: { value: "AABBCCDD" },
    });
    fireEvent.click(screen.getByText("Review"));
    expect(await screen.findByText("Expired")).toBeTruthy();
    expect(screen.queryByText("Approve read access")).toBeNull();
    expect(commands.approveRemoteMcp).not.toHaveBeenCalled();
  });

  it("revokes the selected connection and can separately disable all access", async () => {
    commands.remoteMcpConnections.mockResolvedValue(
      ok([
        {
          id: "session-1",
          client: "Agent",
          redirect_uri: "https://agent.example.org",
        },
      ]),
    );
    mount();
    fireEvent.click(await screen.findByText("Revoke"));
    await waitFor(() =>
      expect(commands.revokeRemoteMcp).toHaveBeenCalledWith("session-1"),
    );
    fireEvent.click(screen.getByText("Disable and revoke all connections"));
    await waitFor(() =>
      expect(commands.configureRemoteMcp).toHaveBeenCalledWith(null),
    );
  });
});
