import { spawnSync } from 'node:child_process';
import { closeSync, mkdirSync, openSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import {
	parseEnvironmentProbe,
	windowsEnvironmentProbe,
} from '../application-integration/platform.mjs';

const selector = '--case=same-url-reload';
const resultPrefix = 'case=same-url-reload ';
function passRecord(finishes, afterVeto) {
	return (
		`${resultPrefix}same_url_veto_observed=true original_ephemeral_memory_survived=true ` +
		`load_starts=1 load_finishes=${finishes} order=[Navigation, LoadStarted, LoadFinished, Armed, SameUrlVeto, ${afterVeto}] verdict=Ok(())`
	);
}

const expectedResult = passRecord(1, 'Survived');
const windowsAlternatives = [
	passRecord(2, 'PostVetoLoadFinished, Survived'),
	passRecord(2, 'Survived, PostVetoLoadFinished'),
];

function capture(command, args, { directory, label, env, timeout }) {
	// Use files rather than pipes so engine children cannot keep the capture open.
	const stdoutPath = path.join(directory, `${label}.stdout.log`);
	const stderrPath = path.join(directory, `${label}.stderr.log`);
	const stdout = openSync(stdoutPath, 'w');
	try {
		const stderr = openSync(stderrPath, 'w');
		try {
			const child = spawnSync(command, args, {
				env,
				timeout,
				killSignal: 'SIGKILL',
				stdio: ['ignore', stdout, stderr],
			});
			return {
				status: child.status,
				signal: child.signal,
				error: child.error?.message ?? null,
				stdout: readFileSync(stdoutPath, 'utf8'),
				stderr: readFileSync(stderrPath, 'utf8'),
			};
		} finally {
			closeSync(stderr);
		}
	} finally {
		closeSync(stdout);
	}
}

function checkProcess({ error, signal, status }) {
	if (error || signal || !Number.isInteger(status)) {
		throw new Error(error ?? `Process did not exit normally (signal: ${signal})`);
	}
}

function checkPreflight(child, platform, env) {
	checkProcess(child);
	if (platform === 'linux') {
		const displayError = `xdpyinfo:  unable to open display "${env.DISPLAY}".`;
		if (child.status === 1 && !child.stdout.trim() && child.stderr.trim() === displayError) {
			return 'desktop-unavailable';
		}
		if (child.status === 0 && !child.stderr.trim() && /^name of display:/m.test(child.stdout)) {
			return null;
		}
	} else if (child.status === 0 && !child.stderr.trim()) {
		return parseEnvironmentProbe(child.stdout, platform).reason;
	}
	throw new Error(`Unexpected desktop preflight output or exit (status: ${child.status})`);
}

function processRecord({ status, signal, error }) {
	return { exitCode: status, signal, error };
}

export function runProbe({ directory, executable, platform, env, invoke = capture }) {
	const result = { platform, case: 'same-url-reload', status: 'runner-error', exitCode: 4 };
	try {
		const preflightOptions = { directory, env, label: 'preflight', timeout: 30_000 };
		let preflight;
		if (platform === 'win32') {
			preflight = invoke(
				'powershell.exe',
				['-NoLogo', '-NoProfile', '-NonInteractive', '-Command', windowsEnvironmentProbe],
				preflightOptions,
			);
		} else if (platform === 'linux') {
			if (!env.DISPLAY || !env.DBUS_SESSION_BUS_ADDRESS) {
				throw new Error('Expected an Xvfb display and D-Bus session');
			}
			preflight = invoke('xdpyinfo', [], preflightOptions);
		} else {
			throw new Error(`Unsupported runner platform: ${platform}`);
		}
		result.preflight = processRecord(preflight);
		const unavailable = checkPreflight(preflight, platform, env);
		if (unavailable) {
			return { ...result, status: 'environment-unavailable', exitCode: 3, reason: unavailable };
		}

		const child = invoke(executable, [selector], {
			directory,
			env,
			label: 'probe',
			timeout: 20_000,
		});
		result.probe = processRecord(child);
		checkProcess(child);
		if (child.status !== 0) {
			return { ...result, status: 'probe-failed', exitCode: child.status };
		}
		const records = child.stdout.split(/\r?\n/).filter((line) => line.startsWith(resultPrefix));
		const expected =
			records[0] === expectedResult ||
			(platform === 'win32' && windowsAlternatives.includes(records[0]));
		if (records.length !== 1 || !expected) {
			return {
				...result,
				status: 'invalid-evidence',
				reason: 'Expected one exact native PASS record',
			};
		}
		return { ...result, status: 'passed', exitCode: 0 };
	} catch (error) {
		return { ...result, reason: error.message };
	}
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
	const [directory, executable] = process.argv.slice(2);
	mkdirSync(directory, { recursive: true });
	const result = runProbe({
		directory,
		executable: path.resolve(executable),
		platform: process.platform,
		env: process.env,
	});
	const report = `${JSON.stringify(result, null, 2)}\n`;
	writeFileSync(path.join(directory, 'result.json'), report);
	console.log(report.trimEnd());
	// A shell can truncate a Windows crash status to eight bits. Never turn it into a pass.
	const truncatedFailure = result.exitCode !== 0 && result.exitCode % 256 === 0;
	process.exitCode = truncatedFailure ? 4 : result.exitCode;
}
