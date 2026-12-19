# Dependency maintenance

## Current baseline

Use stable releases, not Tauri 3 prereleases. The dependency refresh retains Tauri 2 and Svelte 5, static/client-only SvelteKit deployment, and the existing ProseMirror content model.

- Rust: Tauri 2.12.5, tauri-build 2.7.4, opener 2.7.3; Rust 1.90 minimum.
- Frontend: SvelteKit 3, Vite 8, Paraglide JS 3, Storybook 10, Vitest 5, and current ProseMirror packages. Manifests and lockfiles hold exact resolved versions.
- TypeScript remains on 6: current SvelteKit and svelte-check peer ranges do not support TypeScript 7. Node types remain on 24 to match CI's Node.js major.
- pnpm 12.4.1 is pinned in `package.json`. Node.js must satisfy `^22.22.2 || ^24.15.0 || >=26.0.0`, following jsdom's engine requirement.

- **Approved macOS baseline:** macOS 13.3 Ventura or newer, configured through `bundle.macOS.minimumSystemVersion` in `src-tauri/tauri.conf.json`. Older macOS releases are no longer supported. This does not pin the WebKit version or guarantee identical pagination across platforms. Runtime behavior on the oldest supported macOS version still requires validation.

SvelteKit 3 configuration is passed directly to `sveltekit({ adapter, preprocess, alias })` in `vite.config.ts`; this differs from SvelteKit 2's standalone configuration. The installed `@sveltejs/kit/vite` `Config` type accepts the adapter and compatibility aliases and extends the Svelte Vite plugin options for preprocessing. SvelteKit 3 explicitly rejects `svelte.config.js` and `svelte.config.ts`, so do not restore those files based on v2 guidance. `tsconfig.json` extends `$app/tsconfig`. Compatibility aliases preserve existing `$lib` and `@/*` imports, although SvelteKit deprecates this alias configuration. Vitest resolves the Svelte client runtime for DOM tests.

The deprecated Paraglide SvelteKit adapter is replaced by the Paraglide JS Vite plugin. It emits physical message modules for standalone fixtures, selects the browser's preferred supported language, and falls back to English without locale URL routing. This makes the old configuration's intended preferred-language behavior explicit; the old adapter did not support that strategy option. The injected `LocaleManager` still initializes independently to English, as before; a unified locale authority remains an open design task.

The app uses plain CSS and first-party shared controls. The app stylesheet provides theme variables and base styles. The existing drag-and-drop and Phosphor icon libraries remain installed. See the [shared components guide](../packages-js/components/README.md) for the controls.

## Updating and auditing

Run from the repository root:

```sh
pnpm outdated
pnpm update --latest
pnpm update --depth 100
pnpm audit
pnpm peers check
pnpm install --frozen-lockfile
pnpm check
pnpm check:performance
pnpm lint
pnpm test:unit:ci
pnpm test:e2e
pnpm test:performance
pnpm build
pnpm build-storybook
```

Review major-release migration guides and peer ranges before accepting a blanket update. `pnpm update --depth 100` refreshes transitive dependencies within their declared ranges; do not force incompatible major versions just to silence an audit.

For Rust, with cargo-audit installed:

```sh
cargo install cargo-audit --locked
cargo update --manifest-path src-tauri/Cargo.toml
cargo audit --file src-tauri/Cargo.lock
cargo check --manifest-path src-tauri/Cargo.toml --locked
```

Commit both lockfiles with dependency changes. Audits cover published advisories, not proof that the application or its plugin model is secure. Never bypass Tauri capability controls or suppress advisories merely to obtain a clean report.

## Outstanding upstream reports

The November 2026 refresh reduced pnpm's reported findings from 169 (including seven critical) to one low-severity finding:

- `deepmerge` 4.3.1, pulled in by `@sveltejs/vite-plugin-svelte`, has a prototype-poisoning advisory with no published patched version. No override or ignore rule is applied. Track the upstream plugin/dependency fix.

RustSec reports no vulnerability findings, but five warnings remain in Tauri's transitive graph:

- `proc-macro-error` 1.0.4: unmaintained, RUSTSEC-2024-0370.
- `zbus_names` 4.3.5: unmaintained, RUSTSEC-2026-0371.
- `zvariant` 5.15.1: unmaintained, RUSTSEC-2026-0370.
- `zvariant_derive` 5.15.1: unmaintained, RUSTSEC-2026-0372.
- `glib` 0.18.5: unsound iterator implementations, RUSTSEC-2024-0429; fixed in 0.20+, but the GTK dependency chain still requires 0.18. This is relevant to the Linux dependency graph even when checking on macOS. A forced incompatible override is not a safe fix.

`array-stream-plus` declares TypeScript 5.6. This peer-metadata warning is not a security advisory. The tested paths work with the current toolchain, but that does not establish compatibility for every upstream API. Do not silently widen the range or ignore the warning globally.
