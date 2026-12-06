# Spec: web-verify - V1

Module `web-verify` of [capability-map.md](capability-map.md). Depends on
`data-store`. Status: approved.

## Objective

Members verify on a page served by the Rust program, behind nginx, behaving as
the PHP pages do today (as on the verification page branch, once merged).
Production switches over only at `cutover`.

## Tech Stack

As `data-store`, plus `axum` (web), `askama` (HTML templates, escaped by
default), `reqwest` with `rustls` and the system's trusted certificates
(CAPTCHA services) and `serde`.

## Commands

As `data-store`. `xeb serve` starts the web server.

```
TARGET=rust ./tests/run.sh web
```

## Project Structure

```
app/src/web/              routes, page state, CAPTCHA checks
app/templates/            page templates
app/assets/               stylesheets and logo, built into the program
infrastructure/nginx/app.conf   reverse proxy only; replaces default.conf at cutover
```

## Behaviour

### Addresses (unchanged, so existing links keep working)

| Request | Result |
|---------|--------|
| `GET /?actid=` and `GET /verify/index.php?actid=` | hCaptcha page |
| `GET /verify/index_recaptcha.php?actid=` | reCAPTCHA page; without its keys, redirects to the hCaptcha page |
| `POST /verify/verify.php` | hCaptcha submission |
| `POST /verify/verify_recaptcha.php` | reCAPTCHA submission |
| `GET /healthz` | success only if the database answers |

### Pages

- States: no ID given; ID unknown; already verified; ready to verify.
- Messages come from a fixed list chosen by `status`; the address can never
  supply text or claim success. Success is read from the database.
- jQuery is removed. The page uses a few lines of plain JavaScript, with no
  front-end build.
- The verify button starts disabled, is enabled when the CAPTCHA succeeds, and
  disabled again if it expires or errors.
- The reCAPTCHA link appears only when both its keys are set.

### Submissions

- A missing token, a refusal, an unreadable answer, a timeout (15 seconds) or an
  untrusted certificate leaves the member unverified, with "Try again".
- Sent to the service: secret and token; for hCaptcha also the site key. Every
  value is form encoded.
- The visitor's real address (`remoteip`) is sent. It is taken only
  from the trusted proxy chain: nginx takes it from the external proxy, ignores
  what the visitor claims, and passes it on. If it cannot be established, it is
  left out. It is not stored or logged by the program. Today the services receive
  an internal proxy address.
- On success the record is marked verified with the time. An already verified
  record is left unchanged (today the time is reset).
- A database failure shows "unavailable" with status 503. No page shows internal
  details; they go to the log.

### nginx

Forwards every request to the program, serves no files and mounts no source.
Its access log records the path without the query string, because
the verification link ID is in it and is enough to open that member's page.

## Settings

`XEN_HCAPTCHA_SITEKEY`, `XEN_HCAPTCHA_SECRET`, `XEN_RECAPTCHA_SITEKEY`,
`XEN_RECAPTCHA_SECRET` (same names), the test-only `XEN_HCAPTCHA_VERIFY_URL` and
`XEN_RECAPTCHA_VERIFY_URL`, and `XEB_LISTEN` (default `0.0.0.0:8080`). Startup
fails if the hCaptcha settings are missing.

## Code Style

```rust
/// Anything but a clear yes is a no.
async fn captcha_accepts(client: &reqwest::Client, url: &Url, form: &[(&str, &str)]) -> bool {
    match request(client, url, form).await {
        Ok(verdict) => verdict.success,
        Err(error) => {
            tracing::warn!(%error, "captcha service gave no verdict");
            false
        }
    }
}
```

## Testing Strategy

- The parity suite's web scenarios run against the Rust pages unchanged,
  including the untrusted certificate scenario.
- Tests in `app/tests/` cover page states and submissions with a fake CAPTCHA
  service and a real database.
- One check in a real browser that the page looks as it does today and the button
  behaves. A real CAPTCHA is tried at `cutover`.

## Boundaries

- Always: fail closed; escape all output; parameterised queries.
- Ask first: new addresses, new third-party scripts or fonts.
- Never: contact real CAPTCHA services from tests; log tokens, link IDs or
  secrets; change the production nginx configuration or compose file.

## Success Criteria

1. Every web scenario passes with `TARGET=rust`, except those that also need the
   bot, which are reported as pending.
2. A link issued by the current bot and copied into PostgreSQL verifies.
3. nginx's configuration has no `root`, file serving or PHP, and the pages,
   stylesheets and logo load through it.
4. After the test run, no log contains a link ID or token.
   The fake CAPTCHA service receives the visitor's address as reported by the
   trusted proxy, and not one the visitor claims.
5. Without reCAPTCHA keys there is no reCAPTCHA link and no reCAPTCHA submission
   is accepted.
6. `/healthz` fails while the database is stopped and recovers afterwards.

## Out of Scope (Deferred)

- Redesigning the page, and cleaner addresses.
- Rate limiting and a content security policy.
- Dropping the third-party stylesheets and fonts.
- Removing reCAPTCHA: kept for now.

## Open Questions

None. At planning, confirm how the external `nginx-proxy` passes the address.
