import { access, lstat, realpath, readdir, mkdir, open, readFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { constants } from 'node:fs';
import path from 'node:path';

export class EnvironmentUnavailable extends Error {}

export function platformPlan(platform, target, artifacts) {
	const paths = platform === 'win32' ? path.win32 : path.posix;
	const debug = paths.join(target, 'debug');
	const common = ['exec', 'tauri', 'build', '--debug'];
	if (platform === 'darwin') {
		return {
			buildArgs: [...common, '--bundles', 'app', '--no-sign', '--ci'],
			artifactKind: 'macos-app',
			executable: paths.join(
				debug,
				'bundle/macos/Application Integration Fixture.app/Contents/MacOS/application-integration-fixture',
			),
			seed: paths.join(debug, 'seed'),
		};
	}
	if (platform === 'win32') {
		return {
			buildArgs: [...common, '--no-bundle', '--ci'],
			artifactKind: 'windows-embedded-assets-exe',
			executable: paths.join(debug, 'application-integration-fixture.exe'),
			seed: paths.join(debug, 'seed.exe'),
			launcher: paths.join(debug, 'process_launcher.exe'),
		};
	}
	if (platform === 'linux') {
		return {
			buildArgs: [...common, '--bundles', 'deb', '--ci'],
			artifactKind: 'linux-extracted-deb',
			bundleDirectory: paths.join(debug, 'bundle/deb'),
			appDir: paths.join(artifacts, 'AppDir'),
			executable: paths.join(artifacts, 'AppDir/usr/bin/application-integration-fixture'),
			seed: paths.join(debug, 'seed'),
		};
	}
	throw new EnvironmentUnavailable(`Unsupported fixture platform: ${platform}`);
}

// Input is an owned directory already canonicalized by Node. Rust canonicalize
// uses the Windows namespace prefix; keep Node's path unchanged for cleanup checks.
export function nativeParentPath(parent, platform = process.platform) {
	return platform === 'win32' ? path.win32.toNamespacedPath(parent) : parent;
}

export async function requireFile(filename, description) {
	try {
		if (!(await lstat(filename)).isFile()) {
			throw new Error('not a regular file');
		}
	} catch (error) {
		throw new EnvironmentUnavailable(`${description} unavailable: ${filename}: ${error.message}`);
	}
	return filename;
}

// Resolve only real executable files. In particular, never send .cmd/.bat shims to a shell.
export async function findTool(
	name,
	{ platform = process.platform, env = process.env, cwd = process.cwd() } = {},
) {
	const paths = platform === 'win32' ? path.win32 : path.posix;
	const executable = platform === 'win32' && !paths.extname(name) ? `${name}.exe` : name;
	if (platform === 'win32' && !/\.exe$/i.test(executable)) {
		throw new EnvironmentUnavailable(`A direct .exe is required, not a command shim: ${name}`);
	}
	const searchPath = Object.entries(env).find(([key]) => key.toUpperCase() === 'PATH')?.[1] ?? '';
	let candidates;
	if (paths.isAbsolute(executable)) {
		candidates = [executable];
	} else {
		const pathEntries = searchPath.split(paths.delimiter);
		const directories = pathEntries.filter(Boolean);
		candidates = directories.map((directory) =>
			paths.resolve(cwd, directory.replace(/^"|"$/g, ''), executable),
		);
	}
	for (const candidate of candidates) {
		try {
			await access(candidate, platform === 'win32' ? constants.F_OK : constants.X_OK);
			const resolved = await realpath(candidate);
			await requireFile(resolved, name);
			// Multicall proxies such as rustup dispatch on the invoked filename.
			// Validate the target, but execute the original cargo/rustc path.
			return candidate;
		} catch {
			// Continue through PATH; a missing tool is reported after all candidates.
		}
	}
	throw new EnvironmentUnavailable(`Required executable not found: ${name}`);
}

export async function pnpmInvocation({ platform = process.platform, env = process.env } = {}) {
	const cli = env.WIDE_FIXTURE_PNPM_CLI;
	if (cli) {
		if (!path.isAbsolute(cli) || !/\.(?:cjs|mjs|js)$/i.test(cli)) {
			throw new EnvironmentUnavailable(
				'WIDE_FIXTURE_PNPM_CLI must be an absolute pnpm JavaScript entry path',
			);
		}
		await requireFile(cli, 'pnpm JavaScript CLI');
		return { command: process.execPath, prefix: [cli], cli };
	}
	if (platform === 'win32') {
		throw new EnvironmentUnavailable(
			'Windows requires WIDE_FIXTURE_PNPM_CLI pointing to the installed pnpm JavaScript entry; pnpm.cmd is not executed',
		);
	}
	const command = await findTool('pnpm', { platform, env });
	return { command, prefix: [], cli: command };
}

export async function copyLauncher(source, artifacts) {
	await requireFile(source, 'Prebuilt process launcher');
	const directory = path.join(artifacts, 'supervisor');
	await mkdir(directory);
	const executable = path.join(directory, 'process_launcher.exe');
	const bytes = await readFile(source);
	const file = await open(executable, 'wx', 0o500);
	try {
		await file.writeFile(bytes);
	} finally {
		await file.close();
	}
	return { executable, sha256: createHash('sha256').update(bytes).digest('hex') };
}

export function parseEnvironmentProbe(output, platform) {
	let value;
	try {
		value = JSON.parse(output.trim());
	} catch {
		throw new Error('Malformed environment probe JSON');
	}
	const reasons =
		platform === 'win32'
			? ['desktop-unavailable', 'webview2-unavailable']
			: ['desktop-unavailable', 'webkit-unavailable'];
	if (
		!value ||
		typeof value.available !== 'boolean' ||
		!value.details ||
		typeof value.details !== 'object' ||
		Array.isArray(value.details) ||
		(value.available ? value.reason !== null : !reasons.includes(value.reason))
	) {
		throw new Error('Invalid environment probe result');
	}
	return value;
}

export function requireAvailableEnvironment(value) {
	if (!value.available) {
		throw new EnvironmentUnavailable(`Environment probe confirmed: ${value.reason}`);
	}
	return value;
}

export async function selectDeb(directory) {
	const entries = await readdir(directory);
	const names = entries.filter((name) => name.endsWith('.deb'));
	names.sort();
	if (names.length !== 1) {
		throw new Error(`Expected exactly one self-built .deb in ${directory}; found ${names.length}`);
	}
	return requireFile(path.join(directory, names[0]), 'Debian artifact');
}

// Read-only native desktop and installed-runtime probe, executed through the job launcher.
export const windowsEnvironmentProbe = `
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class FixtureDesktop { [DllImport("user32.dll", SetLastError=true)] public static extern IntPtr OpenInputDesktop(uint flags, bool inherit, uint access); [DllImport("user32.dll")] public static extern bool CloseDesktop(IntPtr desktop); }'
$desktop = [FixtureDesktop]::OpenInputDesktop(0, $false, 3)
if ($desktop -eq [IntPtr]::Zero) {
  @{ available = $false; reason = 'desktop-unavailable'; details = @{ win32Error = [Runtime.InteropServices.Marshal]::GetLastWin32Error() } } | ConvertTo-Json -Compress
  exit 0
}
[void][FixtureDesktop]::CloseDesktop($desktop)
$versions = @()
foreach ($root in @('HKCU:\\Software\\Microsoft\\EdgeUpdate\\Clients', 'HKLM:\\Software\\Microsoft\\EdgeUpdate\\Clients', 'HKLM:\\Software\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients')) {
  if (Test-Path $root) {
    foreach ($key in Get-ChildItem $root) {
      $value = Get-ItemProperty $key.PSPath
      if ($value.name -like '*WebView2*' -and $value.pv -and $value.pv -ne '0.0.0.0') { $versions += [string]$value.pv }
    }
  }
}
if ($versions.Count -eq 0) {
  @{ available = $false; reason = 'webview2-unavailable'; details = @{ desktop = 'available' } } | ConvertTo-Json -Compress
  exit 0
}
@{ available = $true; reason = $null; details = @{ desktop = 'available'; webview2Versions = @($versions | Sort-Object -Unique) } } | ConvertTo-Json -Compress
`;
