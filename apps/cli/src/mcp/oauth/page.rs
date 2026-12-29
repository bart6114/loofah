use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse, Response};

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(super) fn consent(
    ticket: &str,
    code: &str,
    client: &str,
    redirect: &str,
    status: StatusCode,
) -> Response {
    let nonce = uuid::Uuid::new_v4().simple();
    let policy = format!(
        "default-src 'none'; connect-src 'self'; script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'; frame-ancestors 'none'; base-uri 'none'"
    );
    let html = format!(
        r#"<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Connect to Loofah</title>
<style nonce="{nonce}">
body{{font:16px/1.5 system-ui,sans-serif;max-width:31rem;margin:8vh auto;padding:0 24px;color:#21352e}}
h1{{line-height:1.15;letter-spacing:-.03em}}dt{{font-weight:600}}dd{{margin:0 0 .6rem;overflow-wrap:anywhere}}
code{{display:block;font:600 2rem monospace;letter-spacing:.1em;background:#ecf6f1;color:#16543d;text-align:center;padding:1rem;border-radius:.5rem}}
button{{cursor:pointer;font:inherit;padding:.45rem 1rem;border:0;border-radius:.45rem}}button:first-of-type{{background:#15523d;color:white}}
</style>
<h1>Connect to Loofah</h1>
<p>This app wants to search and read your entire vault, including notes, summaries, tasks and full transcripts.</p>
<dl><dt>Client</dt><dd>{client}</dd><dt>Callback</dt><dd>{redirect}</dd></dl>
<p><strong>Only approve if you started this connection yourself.</strong> Never share this code or enter one sent to you.</p>
<code>{code}</code>
<p>Enter the code in Loofah under Settings → Agents or run <b>loof mcp approve {code}</b> on the server. It expires in five minutes.</p>
<form action="/authorize/poll" method="post">
<input type="hidden" name="ticket" value="{ticket}">
<button type="submit">Check approval</button>
<button type="submit" name="cancel" value="yes">Cancel</button>
</form>
<p role="status">Waiting for approval…</p>
<script nonce="{nonce}">
const form = document.forms[0];
const message = document.querySelector('[role=status]');
let submitting = false;
form.onsubmit = () => {{ submitting = true; }};
async function check() {{
    const body = new URLSearchParams(new FormData(form));
    body.set("check", "1");
    try {{
        const res = await fetch(form.action, {{ method: "POST", body }});
        if (submitting) return;
        if (res.status === 204) return form.submit();
        if (res.status === 202) return setTimeout(check, 2500);
        if (res.status === 410) {{
            form.hidden = true;
            message.textContent = "This code has expired. Start a new connection in your app.";
            return;
        }}
    }} catch {{}}
    message.textContent = "Could not reach Loofah. Try checking approval again.";
}}
setTimeout(check, 2500);
</script></html>"#,
        client = escape(client),
        redirect = escape(redirect),
    );
    (
        status,
        [
            (header::CONTENT_SECURITY_POLICY, policy.as_str()),
            (header::REFERRER_POLICY, "origin"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        Html(html),
    )
        .into_response()
}
