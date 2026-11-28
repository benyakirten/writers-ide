import { appendFile, readFile, realpath, stat } from 'node:fs/promises';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

export async function resolvePnpmCli(dest) {
	if (typeof dest !== 'string' || !path.isAbsolute(dest)) {
		throw new Error('PNPM_SETUP_DEST must be the absolute pnpm/action-setup destination');
	}
	// Read the installed manifest directly: package exports can hide package.json and bin paths.
	const directory = path.join(dest, 'node_modules', 'pnpm');
	const manifestPath = path.join(directory, 'package.json');
	const manifest = JSON.parse(await readFile(manifestPath, 'utf8'));
	const bin = typeof manifest.bin === 'string' ? manifest.bin : manifest.bin?.pnpm;
	if (manifest.name !== 'pnpm' || typeof bin !== 'string' || bin.length === 0) {
		throw new Error(`Installed pnpm manifest has no pnpm bin entry: ${manifestPath}`);
	}
	// pnpm 12 declares a native bin (pnpm/pnpm.exe). Its shipped Node/Corepack entry
	// remains bin/pnpm.mjs; do not pass the native bin or a command shim to Node.
	const entry = /\.(?:cjs|mjs|js)$/i.test(bin) ? bin : 'bin/pnpm.mjs';
	const cli = await realpath(path.resolve(directory, entry));
	if (!/\.(?:cjs|mjs|js)$/i.test(cli) || !(await stat(cli)).isFile()) {
		throw new Error(`Installed pnpm JavaScript CLI is not a JavaScript file: ${cli}`);
	}
	return cli;
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
	const cli = await resolvePnpmCli(process.env.PNPM_SETUP_DEST);
	if (!process.env.GITHUB_ENV) {
		throw new Error('GITHUB_ENV is required to export WIDE_FIXTURE_PNPM_CLI');
	}
	if (/[\r\n]/.test(cli)) {
		throw new Error('Installed pnpm JavaScript CLI path must not contain newlines');
	}
	await appendFile(process.env.GITHUB_ENV, `WIDE_FIXTURE_PNPM_CLI=${cli}\n`, 'utf8');
	console.log(`Installed pnpm JavaScript CLI: ${cli}`);
}
