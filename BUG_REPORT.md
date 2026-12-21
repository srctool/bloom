<!-- Template for a bug report. Copy it, fill every section, delete these comments. Paste real output; no secrets, tokens or personal paths. -->

# <Title: what is wrong, in one line>

| | |
|---|---|
| Issue | srctool/bloom#<number> |
| Found by | <person or session, and how: a test, a hand check, CI> |
| Commit | <short sha or release, on which branch> |
| OS | <macOS, Windows or Linux, with the version> |
| FFmpeg | <version and where it came from, or "none"> |

## Steps
1. <…>
2. <…>

## Expected
<What should happen, and the requirement or note that says so (FR-xx, AC-xx).>

## Actual
```
<The real output, error message or screenshot description. Not a summary.>
```

## Scope
<Which crate (`bloom-core`, `bloom-sidecar`), view or protocol method, and what else could be affected. Is it in the plugin API or the protocol?>

## Severity
<blocker: nothing works or data is lost / major: a feature is broken, no workaround / minor: a workaround exists / cosmetic>
