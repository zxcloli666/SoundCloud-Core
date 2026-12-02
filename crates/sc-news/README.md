# sc-news

In-app news toasts state, legacy `news.json` migration, and localized rendering on `sc-app`, `sc-store`, `sc-settings`, and `sc-i18n`.

- Persists dismissed IDs in `state/news.json` (`DOC_VERSION = 1`).
- One-time legacy import of `$APPDATA/news.json` supporting Zustand v0 (`permanentlyDismissed`) and v1 (`dismissed`), filtering non-string/empty entries and deduplicating.
- Publishes the `news.state` slice (`NewsState`) immediately on startup and re-renders when `settings.language` changes.
- Exposes `news.dismiss` (`NewsDismiss { id }`) RPC method.
