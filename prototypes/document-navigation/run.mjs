import { spawnSync } from 'node:child_process';
import { closeSync, mkdirSync, openSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import {
	parseEnvironmentProbe,
	windowsEnvironmentProbe,
} from '../application-integration/platform.mjs';

const defaultCase = 'same-url-reload';
const redirectCase = 'initial-redirect';
const childFrameCase = 'child-frame';
const childFrameCspCase = 'child-frame-csp';
const popupClickCase = 'popup-denial-click';
const popupClickDriver = new URL('./popup-click-x11.sh', import.meta.url);
const popupDenialCase = 'popup-denial';
const continuityOriginal = 'continuity-original';
const continuityReplacement = 'continuity-replacement';
const linuxStatusCase = 'linux-status-readiness';
const linuxPolicyCase = 'linux-policy-installation';
const linuxPolicyDenialCase = 'linux-policy-installation-denial';
// Match the native report in linux_policy/native.rs and the trace in linux_policy.rs.
const linuxPolicyPassRecord =
	`case=${linuxPolicyCase} order=[BootstrapCommitted, BootstrapFinished, PolicyInstalled, WorkspaceRequested, ` +
	'DirectNavigation, DirectMainResource, WorkspaceCommitted, WorkspaceFinished, ObservationComplete] verdict=Ok(())';
const linuxPolicyDenialPassRecord =
	`case=${linuxPolicyDenialCase} order=[BootstrapCommitted, BootstrapFinished, PolicyInstalled, ` +
	'UnexpectedEntryRequested, DirectUnexpectedNavigation, DirectIgnoreApplied, ObservationComplete] verdict=Ok(())';
const statusPassRecords = [
	'EvaluationCompleted, ConnectReceived',
	'ConnectReceived, EvaluationCompleted',
].map(
	(order) =>
		`case=${linuxStatusCase} order=[BootstrapCommitted, BootstrapFinished, PolicyInstalled, WorkspaceRequested, ` +
		`DirectNavigation, DirectMainResource, WorkspaceCommitted, WorkspaceFinished, WaitingWithZeroAttempts, SignalRequested, ${order}, ObservationComplete] verdict=Ok(())`,
);
const enrollmentOrders = new Map([
	[
		'enrollment-startup',
		'Navigation, LoadStarted, LoadFinished, Ready, ChallengeIssued, ChallengeAccepted',
	],
	[
		'enrollment-early',
		'Navigation, LoadStarted, LoadFinished, EarlyBusy, Ready, ChallengeIssued, ChallengeAccepted',
	],
	[
		'enrollment-duplicate',
		'Navigation, LoadStarted, LoadFinished, Ready, ChallengeIssued, ChallengeAccepted, DuplicateRefused, DuplicateConfirmed',
	],
	[
		'enrollment-replacement',
		'Navigation, LoadStarted, LoadFinished, ReplacementRequested, ReplacementNavigation, ReplacementLoadStarted, ReplacementLoadFinished, ReplacementRefused, ReplacementConfirmed',
	],
]);
const allowedCases = [
	defaultCase,
	'same-url-replace',
	redirectCase,
	childFrameCase,
	childFrameCspCase,
	popupDenialCase,
	popupClickCase,
	continuityOriginal,
	continuityReplacement,
	...enrollmentOrders.keys(),
	linuxPolicyCase,
	linuxPolicyDenialCase,
	linuxStatusCase,
];
const continuityOriginalPassRecord =
	'case=continuity-original challenge_accepted=true challenge_refused=false load_starts=1 load_finishes=1 ' +
	'order=[Navigation, LoadStarted, LoadFinished, Armed, DeliveryAttempted, ChallengeAccepted] verdict=Ok(())';
const continuityReplacementPassRecord =
	'case=continuity-replacement challenge_accepted=false challenge_refused=true load_starts=2 load_finishes=2 ' +
	'order=[Navigation, LoadStarted, LoadFinished, Armed, ReplacementNavigation, ReplacementLoadStarted, ReplacementLoadFinished, ReplacementReady, DeliveryAttempted, ChallengeRefused] verdict=Ok(())';
const popupDenialPassRecord =
	'case=popup-denial popup_denial_observed=true original_ephemeral_memory_survived=true ' +
	'load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, Armed, PopupDenied, Survived] verdict=Ok(())';
const childFrameCspPassRecord =
	'case=child-frame-csp frame_src_enforcement_observed=true original_ephemeral_memory_survived=true ' +
	'load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, Armed, FrameSrcEnforced, Survived] verdict=Ok(())';
const childFramePassRecord =
	'case=child-frame child_frame_veto_observed=true original_ephemeral_memory_survived=true ' +
	'load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, Armed, ChildFrameVeto, Survived] verdict=Ok(())';
const redirectPassRecord =
	'case=initial-redirect redirect_veto_observed=true original_ephemeral_memory_survived=true ' +
	'load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, RedirectVeto, Armed, Survived] verdict=Ok(())';

const windowsRedirectPassRecord =
	'case=initial-redirect redirect_veto_observed=true original_ephemeral_memory_survived=true ' +
	'load_starts=1 load_finishes=2 order=[Navigation, LoadStarted, LoadFinished, RedirectVeto, PostVetoLoadFinished, Armed, Survived] verdict=Ok(())';

function passRecord(selectedCase, finishes, afterVeto) {
	return (
		`case=${selectedCase} same_url_veto_observed=true original_ephemeral_memory_survived=true ` +
		`load_starts=1 load_finishes=${finishes} order=[Navigation, LoadStarted, LoadFinished, Armed, SameUrlVeto, ${afterVeto}] verdict=Ok(())`
	);
}

function popupClickPassRecord(clickAndDenial) {
	return (
		'case=popup-denial-click popup_denial_observed=true trusted_click_reported=true original_ephemeral_memory_survived=true ' +
		`load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, Armed, ClickReady, ${clickAndDenial}, Survived] verdict=Ok(())`
	);
}

function matchesPassRecord(record, selectedCase, platform) {
	if (selectedCase === linuxStatusCase) {
		return platform === 'linux' && statusPassRecords.includes(record);
	}
	if (selectedCase === linuxPolicyCase) {
		return platform === 'linux' && record === linuxPolicyPassRecord;
	}
	if (selectedCase === linuxPolicyDenialCase) {
		return platform === 'linux' && record === linuxPolicyDenialPassRecord;
	}
	const enrollmentOrder = enrollmentOrders.get(selectedCase);
	if (enrollmentOrder) {
		return record === `case=${selectedCase} order=[${enrollmentOrder}] verdict=Ok(())`;
	}
	if (selectedCase === continuityOriginal) {
		return record === continuityOriginalPassRecord;
	}
	if (selectedCase === continuityReplacement) {
		return record === continuityReplacementPassRecord;
	}
	if (selectedCase === popupClickCase) {
		return (
			record === popupClickPassRecord('PopupDenied, TrustedClickReported') ||
			record === popupClickPassRecord('TrustedClickReported, PopupDenied')
		);
	}
	if (selectedCase === popupDenialCase) {
		return record === popupDenialPassRecord;
	}
	if (selectedCase === childFrameCspCase) {
		return record === childFrameCspPassRecord;
	}
	if (selectedCase === childFrameCase) {
		return record === childFramePassRecord;
	}
	if (selectedCase === redirectCase) {
		return (
			record === redirectPassRecord ||
			(platform === 'win32' && record === windowsRedirectPassRecord)
		);
	}
	if (record === passRecord(selectedCase, 1, 'Survived')) {
		return true;
	}
	return (
		platform === 'win32' &&
		(record === passRecord(selectedCase, 2, 'PostVetoLoadFinished, Survived') ||
			record === passRecord(selectedCase, 2, 'Survived, PostVetoLoadFinished'))
	);
}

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

export function runProbe({
	directory,
	executable,
	platform,
	env,
	selectedCase = defaultCase,
	invoke = capture,
}) {
	const result = { platform, case: selectedCase, status: 'runner-error', exitCode: 4 };
	try {
		if (!allowedCases.includes(selectedCase)) {
			throw new Error(`Expected a probe case from: ${allowedCases.join(', ')}`);
		}
		const linuxOnly = [linuxPolicyCase, linuxPolicyDenialCase, linuxStatusCase];
		if (linuxOnly.includes(selectedCase) && platform !== 'linux') {
			throw new Error(`${selectedCase} requires Linux with WebKitGTK`);
		}
		const useClick = selectedCase === popupClickCase;
		if (useClick && (platform !== 'linux' || env.NAVIGATION_PROBE_OWNED_XVFB !== '1')) {
			throw new Error('popup-denial-click requires the owned Ubuntu Xvfb session');
		}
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

		const command = useClick ? 'bash' : executable;
		const args = useClick
			? [fileURLToPath(popupClickDriver), directory, executable]
			: [`--case=${selectedCase}`];
		const child = invoke(command, args, {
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
		const lines = child.stdout.split(/\r?\n/);
		const strictRecord = selectedCase === linuxPolicyDenialCase || selectedCase === linuxStatusCase;
		const records = lines.filter((line) =>
			(strictRecord ? line.trimStart() : line).startsWith('case='),
		);
		const stderrHasRecord = strictRecord && /^\s*case=/m.test(child.stderr);
		if (
			stderrHasRecord ||
			records.length !== 1 ||
			!matchesPassRecord(records[0], selectedCase, platform)
		) {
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
	const [directory, executable, selectedCase, ...extra] = process.argv.slice(2);
	if (!directory || !executable || extra.length > 0) {
		console.error(`Usage: node run.mjs <reports> <executable> [${allowedCases.join('|')}]`);
		process.exit(4);
	}
	mkdirSync(directory, { recursive: true });
	const result = runProbe({
		directory,
		executable: path.resolve(executable),
		selectedCase,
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
