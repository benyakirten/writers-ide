# Source organization — PR change log

## In progress

### [#95](https://github.com/benyakirten/writers-ide/pull/95) — Organize by API before backend work

**In progress / unmerged.** The [contributor standard](../../CONTRIBUTING.md#organize-code-around-apis-and-ownership) and [ownership map](context.md) cover TypeScript, Svelte and Rust. The working branch groups 170 files by responsibility. It preserves package exports, the shared bundled descriptor and existing feature gates. Builders, fixtures, test discovery, embedded paths and current guides follow the moves. The [native access review](../plugins/native-services-plan.md) follows this pass. No plugin authority changed.

**Validation:** the planner pilot retained 512 application plugin tests and both native parity suites passed. After regrouping, the same 62 application plugin, editor state and test-support files ran 1,606 tests. The SDK retained 656 tests in 28 files. The unit pipeline, application and performance typechecks, lint, static build, browser smoke, plugin, live enablement and word-processing suites passed. Browser checks include skipped cases and do not qualify packaged IPC.

The native library passed 774 tests with nine ignored. The configured manuscript benchmark and mode checks passed 19 with two ignored. Native formatting, main-crate Clippy with warnings denied, fixture frontend build and six fixture planner tests passed. Socket and browser checks required execution outside the sandbox. Linux-only startup code was inspected but not compiled on macOS.

## Merged PRs
