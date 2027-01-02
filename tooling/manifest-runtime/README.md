# Private manifest-to-runtime fixture producer

This tooling generates declaration data for the opt-in manifest/runtime fixture. It does not install or import plugins. It does not issue credentials, provide native services, publish registry state or change application startup.

## Setup and generation

Use Rust 1.90 or newer and a Node.js version supported by the repository's `package.json`. Run commands from the repository root. The producer's Node script uses built-in TypeScript type stripping; the supported Node releases provide it. Recorded local validation used Node 26.

Fetch the locked Rust dependencies once. This setup step may access the package registry:

```sh
cargo fetch --locked --manifest-path tooling/manifest-runtime/Cargo.toml
```

Normal generation is offline and locked:

```sh
node tooling/manifest-runtime/generate.mjs
```

The command compiles the private Rust executable and writes `tooling/manifest-runtime/generated/catalog.json`. The generated directory is ignored by Git. Every adapter or browser build must regenerate the file rather than rely on an earlier copy.

A Node build script can call the generator directly:

```js
import { generateManifestRuntimeCatalog } from './tooling/manifest-runtime/generate.mjs';

const { path, bytes, catalog } = await generateManifestRuntimeCatalog();
```

This example belongs in a build script at the repository root. That script calls the generator before building a fixture that consumes the catalog. `path` names the complete output file. `bytes` contains its encoded JSON. `catalog` is a copied, deeply frozen value validated by the same TypeScript boundary used by the fixture. An optional `{ outFile }` argument changes the build output destination, not the package inputs.

`readManifestRuntimeCatalogFile(path, expectedCaseId)` reads at most 2 MiB plus one byte before decoding. It then validates the catalog. The default expected case is `manifest-runtime-v1`. Browser code uses the pure `parseManifestRuntimeCatalog(bytes, expectedCaseId)` or `captureManifestRuntimeCatalog(value, expectedCaseId)` exports from `src/lib/plugins/manifest/manifest-runtime-catalog.ts`. The object entry point copies data before freezing it. Neither function authenticates the producer or reruns dependency resolution.

## Fixed inputs and integrity expectations

The executable accepts no arguments. Its four package paths are fixed under `fixtures/packages/`. It imports the existing internal Rust integrity and manifest modules by source path. It verifies each package against the developer-owned records in `fixtures/expectations.json`, then calls the real `parse_verified` and `resolve` functions. It rejects more than four package inputs before acquisition and more than eight normalized components before resolution. A bounded writer rejects JSON output beyond 2 MiB.

The repository's `.gitattributes` pins everything under `tooling/manifest-runtime/fixtures/` to LF line endings, including on Windows with `core.autocrlf=true`. Checkout conversion would otherwise change the bytes before verification. Do not normalize files inside the producer or regenerate expectations to accommodate checkout conversion.

The expectation file is outside the package directories. Normal generation never updates it or computes replacement expectations from the input files. When intentionally changing a fixture file, review that source change and update its expected byte length and SHA-256 together. These developer-owned expectations are fixture inputs, not installed-package acceptance or publisher authentication. The catalog fingerprint is the existing integrity module's complete file-set fingerprint, not just the manifest digest.

The fixture has eight components:

| Package              | Components                                  |
| -------------------- | ------------------------------------------- |
| `@fixture/services`  | project `editor`, application `global`      |
| `@fixture/consumers` | project `consumer`, application `panel`     |
| `@fixture/blocked`   | project `unsupported`, project `restricted` |
| `@fixture/extras`    | project `styled`, project `healthy`         |

The `restricted` component in `@fixture/blocked` declares all four [supported permission pairs](../../docs/plugins/manifest-resolution.md#strict-parser-boundary) in reverse order. Rust emits `project.files.list`, `project.files.read`, `external.open` and `project.content.read` in that order. The TypeScript tests check the decoded pairs against this order. The component passes static resolution, but the fixture blocks activation because it supplies no native services.

Each package declares `entry.js`. Fixture owners may import these trusted modules explicitly and supply their callbacks through a separate entry table. The catalog never selects an import URL. File membership does not prove that a callback matches the verified bytes. Static imports can evaluate before admission. These files perform no feature startup during module evaluation. The service entry publishes the declared test APIs and command during activation. Other entries have empty activation callbacks. The stylesheet is only a membership fixture; this tooling never loads it.

## Private DTO

The root contains `schemaVersion: 1`, `caseId`, `supportedProfiles`, `fingerprints`, `packages`, flat `components` and `resolution`. The five requested catalog/component/identity/dependency/resolution types are exported from `manifest-runtime-catalog.ts`. They are internal fixture data, not author SDK APIs.

[Stage 5A](../../docs/plugins/content-permission-compatibility.md) changes the permission vocabulary, not the catalog version. The catalog stays at version 1 independently of SQLite registry schema 3. The reader accepts up to four distinct pairs per component. It rejects unknown pairs and project requirements on application components. Older readers reject the content operation.

Issue tags use the `code` field. Component blockers are `unsupported-profile` with `profile`, `self-dependency` or `required-dependency` with `alias`, and `required-cycle` with `cycleIndex`. Dependency issues are `missing-package`, `missing-component`, `self-dependency`, `version-mismatch`, `invalid-binding`, `provider-blocked`, `missing-api` with `id`/`major`, and `missing-command` with `id`/`contractId`/`major`.

Dependencies retain validated version requirements as text with whitespace normalized. TypeScript does not parse that text as SemVer. Required cycles remain indexed groups from Rust. The consumer checks reference coverage but does not recompute the graph or authenticate the JSON channel. Static eligibility remains separate from user intent, fixture admission and runtime availability.

## Focused validation

```sh
cargo test --offline --locked --manifest-path tooling/manifest-runtime/Cargo.toml
cargo clippy --offline --locked --manifest-path tooling/manifest-runtime/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path tooling/manifest-runtime/Cargo.toml --check
node --test tooling/manifest-runtime/generate.test.mjs tooling/manifest-runtime/build.test.mjs
pnpm exec vitest run src/lib/plugins/manifest/manifest-runtime-catalog.test.ts
```

Rust tests include the imported integrity/parser/resolver suites. Fixture tests cover package/component limits, verified resource membership, changed bytes and bounded output. Node tests regenerate the real catalog and exercise bounded file acquisition. A temporary Git repository reproduces CRLF checkout conversion, then applies the repository attributes and verifies every package file against its unchanged expected byte length and SHA-256. The test uses only its temporary index and creates no commit. TypeScript tests also regenerate it before checking the strict schema, exact identifiers, references, encoded byte cap, copies and freezing. The clean-source Node build test verifies that the standalone browser build generates Paraglide output without SvelteKit-generated configuration. Owner tests and the two-page Chromium/WebKit fixture provide separate integration coverage; see the [internal integration guide](../../docs/plugins/manifest-runtime-plan.md). The complete producer/tooling checks also run through `pnpm test:manifest-runtime:build`. None of these checks establishes production import gates or native permissions.
