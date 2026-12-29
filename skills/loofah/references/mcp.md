# MCP tools and resources

Use these tools when CLI access is unavailable or the user specifically requests MCP. Prefer the CLI for agents with shell access. All MCP tools are read-only and idempotent.

| Tool | Use |
| --- | --- |
| `list_meetings` | List recent sessions, or use `query` for relevance-ranked full-text matches; `tags` (all must match) or `untagged` filter by tags, and each result includes its normalized `tags` and its `author` (`null` when the vault owner wrote it). |
| `search_meetings` | Desktop full-text matching, one relevance-ranked session hit with ID, score, and snippets. Fetch transcript details separately. |
| `get_meeting` | Read metadata, canonical note, summaries, and action items. |
| `get_meeting_transcript` | Read the full transcript as `[HH:MM:SS] Speaker: ...` lines, one per speaker turn. |

Resources are available over local stdio only. The optional OAuth-protected HTTP server exposes the same four tools.

- `loofah://meetings/{meeting_id}`
- `loofah://meetings/{meeting_id}/transcript`

Prefer tools when the workflow needs structured JSON. Use resources when the client needs concise Markdown or plain-text context.

MCP startup automatically builds a missing or incompatible shared cache, reporting progress on stderr. Use `loof --json init` for repair. Search and list requests reconcile external edits.
