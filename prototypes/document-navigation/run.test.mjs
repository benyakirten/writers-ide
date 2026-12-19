import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { runProbe } from './run.mjs';

const pass =
	'case=same-url-reload same_url_veto_observed=true original_ephemeral_memory_survived=true ' +
	'load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, Armed, SameUrlVeto, Survived] verdict=Ok(())';
const windowsAvailable = JSON.stringify({
	available: true,
	reason: null,
	details: { desktop: 'available', webview2Versions: ['123.0.0.1'] },
});

function processResult(overrides) {
	return { status: 0, signal: null, error: null, stdout: '', stderr: '', ...overrides };
}

function run(platform, ...children) {
	return runCase(platform, undefined, ...children);
}

function runCase(platform, selectedCase, ...children) {
	const calls = [];
	const result = runProbe({
		directory: 'mock-reports',
		executable: 'mock-probe',
		platform,
		selectedCase,
		env: { DISPLAY: ':99', DBUS_SESSION_BUS_ADDRESS: 'mock', NAVIGATION_PROBE_OWNED_XVFB: '1' },
		invoke(command, args, options) {
			calls.push({ command, args, ...options });
			return children.shift();
		},
	});
	assert.equal(children.length, 0);
	return { result, calls };
}

test('runs only the exact case after bounded platform preflight', () => {
	for (const [platform, command, stdout] of [
		['win32', 'powershell.exe', windowsAvailable],
		['linux', 'xdpyinfo', 'name of display:    :99\n'],
	]) {
		const { result, calls } = run(
			platform,
			processResult({ stdout }),
			processResult({ stdout: `${pass}\r\n` }),
		);
		assert.equal(result.status, 'passed');
		assert.equal(result.exitCode, 0);
		assert.deepEqual(
			calls.map((call) => call.command),
			[command, 'mock-probe'],
		);
		assert.deepEqual(calls[1].args, ['--case=same-url-reload']);
		assert.equal(calls[0].timeout, 30_000);
		assert.equal(calls[1].timeout, 20_000);
	}
});

test('continuity cases require exactly one matching result and no extra loads', () => {
	const original =
		'case=continuity-original challenge_accepted=true challenge_refused=false load_starts=1 load_finishes=1 ' +
		'order=[Navigation, LoadStarted, LoadFinished, Armed, DeliveryAttempted, ChallengeAccepted] verdict=Ok(())';
	const replacement =
		'case=continuity-replacement challenge_accepted=false challenge_refused=true load_starts=2 load_finishes=2 ' +
		'order=[Navigation, LoadStarted, LoadFinished, Armed, ReplacementNavigation, ReplacementLoadStarted, ReplacementLoadFinished, ReplacementReady, DeliveryAttempted, ChallengeRefused] verdict=Ok(())';
	for (const [platform, stdout] of [
		['win32', windowsAvailable],
		['linux', 'name of display:    :99\n'],
	]) {
		const preflight = processResult({ stdout });
		for (const [selectedCase, record] of [
			['continuity-original', original],
			['continuity-replacement', replacement],
		]) {
			const runContinuity = (stdout, status = 0) =>
				runCase(platform, selectedCase, preflight, processResult({ stdout, status }));
			const { result, calls } = runContinuity(`${record}\n`);
			assert.equal(result.status, 'passed');
			assert.deepEqual(calls[1].args, [`--case=${selectedCase}`]);
			assert.equal(runContinuity(record, 1).result.status, 'probe-failed');
			for (const invalid of [
				`${record}\n${record}`,
				selectedCase === 'continuity-original' ? replacement : original,
				record.replace('DeliveryAttempted, ', ''),
				record.replace(/load_finishes=\d/, 'load_finishes=3'),
				record.replace(/, Challenge(Accepted|Refused)/, ''),
			]) {
				assert.equal(runContinuity(invalid).result.status, 'invalid-evidence');
			}
		}
		const missingReady = replacement.replace('ReplacementReady, ', '');
		const invalid = runCase(
			platform,
			'continuity-replacement',
			preflight,
			processResult({ stdout: missingReady }),
		);
		assert.equal(invalid.result.status, 'invalid-evidence');
	}
});

test('trusted click requires Ubuntu and exactly one native record with both observations', () => {
	const selectedCase = 'popup-denial-click';
	assert.equal(runCase('win32', selectedCase).result.status, 'runner-error');
	const preflight = processResult({ stdout: 'name of display:    :99\n' });
	const runClick = (stdout, status = 0) =>
		runCase('linux', selectedCase, preflight, processResult({ stdout, status }));
	const record =
		'case=popup-denial-click popup_denial_observed=true trusted_click_reported=true original_ephemeral_memory_survived=true ' +
		'load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, Armed, ClickReady, PopupDenied, TrustedClickReported, Survived] verdict=Ok(())';
	const readiness = 'popup-denial-click: ready for X11 click';
	const { result, calls } = runClick(`${readiness}\n${record}`);
	assert.equal(result.status, 'passed');
	assert.equal(calls[1].command, 'bash');
	assert.match(calls[1].args[0], /\/popup-click-x11\.sh$/);
	assert.deepEqual(calls[1].args.slice(1), ['mock-reports', 'mock-probe']);
	assert.equal(calls[1].timeout, 20_000);
	const reversed = record.replace(
		'PopupDenied, TrustedClickReported',
		'TrustedClickReported, PopupDenied',
	);
	assert.equal(runClick(reversed).result.status, 'passed');
	for (const invalid of [
		readiness,
		`${record}\n${reversed}`,
		record.replace('PopupDenied, ', ''),
		record.replace('TrustedClickReported, ', ''),
		record.replace('ClickReady, ', ''),
		record.replace('trusted_click_reported=true', 'trusted_click_reported=false'),
		record.replace('load_finishes=1', 'load_finishes=2'),
	]) {
		assert.equal(runClick(invalid).result.status, 'invalid-evidence');
	}
	assert.equal(runClick(record, 1).result.status, 'probe-failed');
});

function mockClickDriver(scenario) {
	const directory = mkdtempSync(path.join(tmpdir(), 'popup-click-test-'));
	const driver = fileURLToPath(new URL('./popup-click-x11.sh', import.meta.url));
	function writeMock(name, body) {
		writeFileSync(path.join(directory, name), `#!/usr/bin/env bash\nset -eu\n${body}\n`, {
			mode: 0o700,
		});
	}
	try {
		writeFileSync(path.join(directory, 'commands'), '');
		writeFileSync(path.join(directory, 'authority'), 'mock');
		writeMock(
			'timeout',
			`[[ "$1 $2" == '--kill-after=1s 1s' ]]
shift 2
exec "$@"`,
		);
		writeMock(
			'mock-probe',
			`[[ "$*" == '--case=popup-denial-click' ]]
if [[ "$MOCK_SCENARIO" == early ]]; then
  echo 'early native failure'
  exit 1
fi
printf '%s\n' "$$" > "$MOCK_DIR/pid"
echo 'popup-denial-click: ready for X11 click'
while [[ ! -f "$MOCK_DIR/clicked" ]]; do sleep 0.03; done
echo 'mock native output'`,
		);
		writeMock(
			'xdotool',
			`printf '%s\n' "$1" >> "$MOCK_DIR/commands"
case "$1" in
  search)
    pid=$(cat "$MOCK_DIR/pid")
    [[ "$*" == "search --onlyvisible --all --pid $pid --name ^Document Navigation Trusted Popup Probe$" ]] || exit 2
    echo 123
    if [[ "$MOCK_SCENARIO" == ambiguous ]]; then echo 456; fi
    ;;
  mousemove)
    [[ "$*" == 'mousemove --window 123 24 18' ]]
    if [[ "$MOCK_SCENARIO" == move-error ]]; then exit 1; fi
    ;;
  getmouselocation)
    printf '%s\\n' X=24 Y=18 SCREEN=0 WINDOW=0
    ;;
  click)
    [[ "$*" == 'click 1' ]]
    touch "$MOCK_DIR/clicked"
    ;;
  *) exit 2 ;;
esac`,
		);
		writeMock(
			'python3',
			`printf 'query-pointer\\n' >> "$MOCK_DIR/commands"
[[ "$*" == '-I - 123' ]]
cat > /dev/null
case "$MOCK_SCENARIO" in
  occluded) echo 'ROOT_CHILD=456 CLIENT_X=24 CLIENT_Y=18' ;;
  root-only) echo 'ROOT_CHILD=0 CLIENT_X=24 CLIENT_Y=18' ;;
  wrong-coordinates) echo 'ROOT_CHILD=123 CLIENT_X=25 CLIENT_Y=18' ;;
  malformed) echo 'ROOT_CHILD=123' ;;
  query-error) echo 'ROOT_CHILD=123 CLIENT_X=24 CLIENT_Y=18'; exit 1 ;;
  *) echo 'ROOT_CHILD=123 CLIENT_X=24 CLIENT_Y=18' ;;
esac`,
		);
		const result = spawnSync('bash', [driver, directory, path.join(directory, 'mock-probe')], {
			encoding: 'utf8',
			timeout: 10_000,
			env: {
				...process.env,
				PATH: `${directory}:${process.env.PATH}`,
				DISPLAY: ':99',
				XAUTHORITY: path.join(directory, 'authority'),
				NAVIGATION_PROBE_OWNED_XVFB: scenario === 'unowned' ? '' : '1',
				MOCK_SCENARIO: scenario,
				MOCK_DIR: directory,
			},
		});
		assert.equal(result.error, undefined);
		return { ...result, commands: readFileSync(path.join(directory, 'commands'), 'utf8') };
	} finally {
		rmSync(directory, { recursive: true, force: true });
	}
}

test(
	'X11 driver waits for readiness and clicks once only on the exact target',
	{ skip: process.platform === 'win32' },
	() => {
		const passing = mockClickDriver('exact');
		assert.equal(passing.status, 0, passing.stderr);
		assert.match(passing.stdout, /mock native output/);
		assert.equal(passing.commands, 'search\nmousemove\nquery-pointer\nclick\n');
		for (const [scenario, status, commands] of [
			['unowned', 4, ''],
			['early', 1, ''],
			['ambiguous', 4, 'search\n'],
			['move-error', 4, 'search\nmousemove\n'],
			['occluded', 4, 'search\nmousemove\nquery-pointer\n'],
			['root-only', 4, 'search\nmousemove\nquery-pointer\n'],
			['wrong-coordinates', 4, 'search\nmousemove\nquery-pointer\n'],
			['malformed', 4, 'search\nmousemove\nquery-pointer\n'],
			['query-error', 4, 'search\nmousemove\nquery-pointer\n'],
		]) {
			const result = mockClickDriver(scenario);
			assert.equal(result.status, status, result.stderr);
			assert.equal(result.commands, commands);
			if (scenario === 'early') {
				assert.match(result.stdout, /early native failure/);
			}
		}
	},
);

test('popup denial requires its sole exact native record on both runner platforms', () => {
	const selectedCase = 'popup-denial';
	const record =
		'case=popup-denial popup_denial_observed=true original_ephemeral_memory_survived=true ' +
		'load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, Armed, PopupDenied, Survived] verdict=Ok(())';
	for (const [platform, stdout] of [
		['linux', 'name of display:    :99\n'],
		['win32', windowsAvailable],
	]) {
		const preflight = processResult({ stdout });
		const invoke = (outcome) => runCase(platform, selectedCase, preflight, processResult(outcome));
		const { result, calls } = invoke({ stdout: record });
		assert.equal(result.status, 'passed');
		assert.deepEqual(calls[1].args, ['--case=popup-denial']);
		for (const invalid of [
			'',
			pass,
			`${record}\n${record}`,
			`${record}\n${pass}`,
			record.replace('Armed, PopupDenied', 'PopupDenied, Armed'),
			record.replace('PopupDenied, ', ''),
			record.replace('popup_denial_observed=true', 'popup_denial_observed=false'),
			record.replace('load_finishes=1', 'load_finishes=2'),
		]) {
			assert.equal(invoke({ stdout: invalid }).result.status, 'invalid-evidence');
		}
		assert.equal(invoke({ status: 1, stdout: record }).result.status, 'probe-failed');
	}
});

const replaceCase = 'same-url-replace';
const replacePass = pass.replace('case=same-url-reload', 'case=same-url-replace');

test('explicit replacement binds the native argument and requires its own sole result', () => {
	const linux = processResult({ stdout: 'name of display:    :99\n' });
	const { result, calls } = runCase(
		'linux',
		replaceCase,
		linux,
		processResult({ stdout: replacePass }),
	);
	assert.equal(result.status, 'passed');
	assert.equal(result.case, replaceCase);
	assert.deepEqual(calls[1].args, ['--case=same-url-replace']);

	for (const stdout of [pass, `${replacePass}\n${pass}`, `${replacePass}\n${replacePass}`]) {
		const { result } = runCase('linux', replaceCase, linux, processResult({ stdout }));
		assert.equal(result.status, 'invalid-evidence');
		assert.equal(result.exitCode, 4);
	}
	assert.equal(
		run('linux', linux, processResult({ stdout: replacePass })).result.status,
		'invalid-evidence',
	);
});

const redirectCase = 'initial-redirect';
const redirectPass =
	'case=initial-redirect redirect_veto_observed=true original_ephemeral_memory_survived=true ' +
	'load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, RedirectVeto, Armed, Survived] verdict=Ok(())';

test('initial redirect passes its exact selector and accepts its exact record on both platforms', () => {
	for (const [platform, stdout] of [
		['linux', 'name of display:    :99\n'],
		['win32', windowsAvailable],
	]) {
		const { result, calls } = runCase(
			platform,
			redirectCase,
			processResult({ stdout }),
			processResult({ stdout: redirectPass }),
		);
		assert.equal(result.status, 'passed');
		assert.equal(result.exitCode, 0);
		assert.equal(result.case, redirectCase);
		assert.equal(calls.length, 2);
		assert.deepEqual(calls[1].args, ['--case=initial-redirect']);
	}
});

const windowsRedirectPass = redirectPass
	.replace('load_finishes=1', 'load_finishes=2')
	.replace('RedirectVeto, Armed', 'RedirectVeto, PostVetoLoadFinished, Armed');

test('initial redirect accepts the exact optional record only on Windows', () => {
	for (const [platform, stdout, expected] of [
		['win32', windowsAvailable, 'passed'],
		['linux', 'name of display:    :99\n', 'invalid-evidence'],
	]) {
		const { result } = runCase(
			platform,
			redirectCase,
			processResult({ stdout }),
			processResult({ stdout: windowsRedirectPass }),
		);
		assert.equal(result.status, expected);
	}
});

test('the Windows initial redirect failure from run 49207239157 still cannot pass', () => {
	const stdout =
		'case=initial-redirect redirect_veto_observed=true original_ephemeral_memory_survived=false ' +
		'load_starts=1 load_finishes=2 order=[Navigation, LoadStarted, LoadFinished, RedirectVeto] verdict=Err("unexpected load finish")';
	const desktop = processResult({ stdout: windowsAvailable });
	for (const [status, expected] of [
		[1, 'probe-failed'],
		[0, 'invalid-evidence'],
	]) {
		const { result } = runCase('win32', redirectCase, desktop, processResult({ status, stdout }));
		assert.equal(result.status, expected);
		assert.equal(result.probe.exitCode, status);
	}
});

test('initial redirect rejects wrong evidence even when the native process exits zero', () => {
	const desktop = processResult({ stdout: windowsAvailable });
	const extraFinish = redirectPass.replace('load_finishes=1', 'load_finishes=2');
	for (const [label, stdout] of [
		['wrong case', redirectPass.replace('case=initial-redirect', 'case=same-url-reload')],
		['duplicate', `${redirectPass}\n${redirectPass}`],
		[
			'wrong veto flag',
			redirectPass.replace('redirect_veto_observed=true', 'redirect_veto_observed=false'),
		],
		[
			'wrong marker evidence',
			redirectPass.replace(
				'original_ephemeral_memory_survived=true',
				'original_ephemeral_memory_survived=false',
			),
		],
		['wrong order', redirectPass.replace('RedirectVeto, Armed', 'Armed, RedirectVeto')],
		['wrong start count', redirectPass.replace('load_starts=1', 'load_starts=2')],
		['wrong finish count', redirectPass.replace('load_finishes=1', 'load_finishes=0')],
		['unlabeled extra finish', extraFinish],
		[
			'ordinary finish event after veto',
			windowsRedirectPass.replace('PostVetoLoadFinished', 'LoadFinished'),
		],
		[
			'duplicate optional finish',
			windowsRedirectPass.replace(
				'PostVetoLoadFinished',
				'PostVetoLoadFinished, PostVetoLoadFinished',
			),
		],
		[
			'Windows extra finish before survival',
			extraFinish.replace('Armed, Survived', 'Armed, PostVetoLoadFinished, Survived'),
		],
		[
			'Windows extra finish after survival',
			extraFinish.replace('Survived]', 'Survived, PostVetoLoadFinished]'),
		],
	]) {
		const { result } = runCase('win32', redirectCase, desktop, processResult({ stdout }));
		assert.equal(result.status, 'invalid-evidence', label);
		assert.equal(result.probe.exitCode, 0, label);
		assert.equal(result.exitCode, 4, label);
	}
});

const childFrameCase = 'child-frame';
const childFramePass =
	'case=child-frame child_frame_veto_observed=true original_ephemeral_memory_survived=true ' +
	'load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, Armed, ChildFrameVeto, Survived] verdict=Ok(())';

test('child-frame passes its exact selector and record on both platforms', () => {
	for (const [platform, stdout] of [
		['linux', 'name of display:    :99\n'],
		['win32', windowsAvailable],
	]) {
		const { result, calls } = runCase(
			platform,
			childFrameCase,
			processResult({ stdout }),
			processResult({ stdout: childFramePass }),
		);
		assert.equal(result.status, 'passed');
		assert.equal(result.exitCode, 0);
		assert.equal(result.case, childFrameCase);
		assert.equal(calls.length, 2);
		assert.deepEqual(calls[1].args, ['--case=child-frame']);
	}
});

test('child-frame rejects missing veto, wrong order, case or counts, and duplicate or old records', () => {
	const desktop = processResult({ stdout: 'name of display:    :99\n' });
	for (const [label, stdout] of [
		['missing veto flag', childFramePass.replace('child_frame_veto_observed=true ', '')],
		['missing veto event', childFramePass.replace('ChildFrameVeto, ', '')],
		['wrong order', childFramePass.replace('Armed, ChildFrameVeto', 'ChildFrameVeto, Armed')],
		['wrong case', childFramePass.replace('case=child-frame', 'case=Child-Frame')],
		['wrong start count', childFramePass.replace('load_starts=1', 'load_starts=2')],
		['wrong finish count', childFramePass.replace('load_finishes=1', 'load_finishes=0')],
		['duplicate', `${childFramePass}\n${childFramePass}`],
		['old record', pass],
		['old record alongside exact record', `${pass}\n${childFramePass}`],
	]) {
		const { result } = runCase('linux', childFrameCase, desktop, processResult({ stdout }));
		assert.equal(result.status, 'invalid-evidence', label);
		assert.equal(result.exitCode, 4, label);
	}
});

test('child-frame rejects an extra Windows finish before or after survival', () => {
	const desktop = processResult({ stdout: windowsAvailable });
	const extraFinish = childFramePass.replace('load_finishes=1', 'load_finishes=2');
	for (const stdout of [
		extraFinish.replace(
			'ChildFrameVeto, Survived',
			'ChildFrameVeto, PostVetoLoadFinished, Survived',
		),
		extraFinish.replace('Survived]', 'Survived, PostVetoLoadFinished]'),
	]) {
		const { result } = runCase('win32', childFrameCase, desktop, processResult({ stdout }));
		assert.equal(result.status, 'invalid-evidence');
		assert.equal(result.exitCode, 4);
	}
});

test('unknown or malformed case names fail before preflight', () => {
	for (const selectedCase of ['', 'unknown', '--case=same-url-replace', 'same-url-replace ']) {
		const { result, calls } = runCase('win32', selectedCase);
		assert.equal(result.status, 'runner-error');
		assert.equal(result.exitCode, 4);
		assert.equal(calls.length, 0);
	}
});

test('confirmed preflight unavailability is nonzero and does not launch', () => {
	const cases = [
		[
			'win32',
			{ stdout: '{"available":false,"reason":"desktop-unavailable","details":{"win32Error":5}}' },
		],
		[
			'win32',
			{
				stdout:
					'{"available":false,"reason":"webview2-unavailable","details":{"desktop":"available"}}',
			},
		],
		['linux', { status: 1, stderr: 'xdpyinfo:  unable to open display ":99".\n' }],
	];
	for (const [platform, preflight] of cases) {
		const { result, calls } = run(platform, processResult(preflight));
		assert.equal(result.status, 'environment-unavailable');
		assert.equal(result.exitCode, 3);
		assert.equal(calls.length, 1);
	}
});

test('malformed preflight, tool errors and timeouts are not unavailability', () => {
	for (const [platform, preflight] of [
		['win32', { stdout: '{not json' }],
		['win32', { stdout: windowsAvailable, stderr: 'PowerShell error', status: 1 }],
		['linux', { status: 1, stderr: 'xdpyinfo: invalid arguments' }],
		['linux', { status: 0, stdout: 'wrong output' }],
		['linux', { status: null, error: 'spawnSync xdpyinfo ENOENT' }],
		['linux', { status: null, signal: 'SIGKILL', error: 'spawnSync xdpyinfo ETIMEDOUT' }],
	]) {
		const { result, calls } = run(platform, processResult(preflight));
		assert.equal(result.status, 'runner-error');
		assert.equal(result.exitCode, 4);
		assert.equal(calls.length, 1);
	}
});

test('zero native exit requires one exact result with veto, survival, counts and order', () => {
	for (const stdout of [
		'',
		`${pass}\n${pass}\n`,
		pass.replace('same_url_veto_observed=true', 'same_url_veto_observed=false'),
		pass.replace(
			'original_ephemeral_memory_survived=true',
			'original_ephemeral_memory_survived=false',
		),
		pass.replace('load_starts=1', 'load_starts=2'),
		pass.replace('load_finishes=1', 'load_finishes=0'),
		pass.replace('Armed, SameUrlVeto', 'SameUrlVeto, Armed'),
		pass.replace('Ok(())', 'Err("unexpected exit")'),
	]) {
		const { result } = run(
			'win32',
			processResult({ stdout: windowsAvailable }),
			processResult({ stdout }),
		);
		assert.equal(result.status, 'invalid-evidence');
		assert.equal(result.probe.exitCode, 0);
		assert.equal(result.exitCode, 4);
	}
});

for (const [selectedCase, record] of [
	['same-url-reload', pass],
	[replaceCase, replacePass],
]) {
	test(`${selectedCase}: accepts either exact post-veto finish order only on Windows`, () => {
		const early = record
			.replace('load_finishes=1', 'load_finishes=2')
			.replace('SameUrlVeto, Survived', 'SameUrlVeto, PostVetoLoadFinished, Survived');
		const late = early.replace('PostVetoLoadFinished, Survived', 'Survived, PostVetoLoadFinished');
		const desktop = processResult({ stdout: windowsAvailable });
		for (const stdout of [early, late]) {
			assert.equal(
				runCase('win32', selectedCase, desktop, processResult({ stdout })).result.status,
				'passed',
			);
			const linux = processResult({ stdout: 'name of display:    :99\n' });
			assert.equal(
				runCase('linux', selectedCase, linux, processResult({ stdout })).result.status,
				'invalid-evidence',
			);
		}
		for (const stdout of [
			`${early}\n${late}\n`,
			late.replace('load_starts=1', 'load_starts=2'),
			late.replace('load_finishes=2', 'load_finishes=1'),
			late.replace('load_finishes=2', 'load_finishes=3'),
			late.replace('PostVetoLoadFinished', 'LoadFinished'),
			early.replace('SameUrlVeto, PostVetoLoadFinished', 'PostVetoLoadFinished, SameUrlVeto'),
			early.replace('PostVetoLoadFinished, Survived', 'PostVetoLoadFinished'),
			late.replace('Ok(())', 'Err("original document reported pagehide")'),
		]) {
			assert.equal(
				runCase('win32', selectedCase, desktop, processResult({ stdout })).result.status,
				'invalid-evidence',
			);
		}
	});
}

test('the Windows failure from run 49187439301 still cannot pass', () => {
	const stdout =
		'case=same-url-reload same_url_veto_observed=true original_ephemeral_memory_survived=false ' +
		'load_starts=1 load_finishes=2 order=[Navigation, LoadStarted, LoadFinished, Armed, SameUrlVeto] verdict=Err("unexpected load finish")';
	const desktop = processResult({ stdout: windowsAvailable });
	const failed = run('win32', desktop, processResult({ status: 1, stdout }));
	assert.equal(failed.result.status, 'probe-failed');
	const zeroExit = run('win32', desktop, processResult({ stdout }));
	assert.equal(zeroExit.result.status, 'invalid-evidence');
});

test('retains the native status or termination error even with apparent PASS output', () => {
	const { result: failed } = run(
		'win32',
		processResult({ stdout: windowsAvailable }),
		processResult({ status: 2, stdout: pass }),
	);
	assert.equal(failed.status, 'probe-failed');
	assert.equal(failed.probe.exitCode, 2);
	assert.equal(failed.exitCode, 2);
	const { result: timedOut } = run(
		'win32',
		processResult({ stdout: windowsAvailable }),
		processResult({ status: null, error: 'ETIMEDOUT', signal: 'SIGKILL', stdout: pass }),
	);
	assert.equal(timedOut.status, 'runner-error');
	assert.deepEqual(timedOut.probe, { exitCode: null, error: 'ETIMEDOUT', signal: 'SIGKILL' });
	assert.equal(timedOut.exitCode, 4);
});

const cspCase = 'child-frame-csp';
const cspPass =
	'case=child-frame-csp frame_src_enforcement_observed=true original_ephemeral_memory_survived=true ' +
	'load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, Armed, FrameSrcEnforced, Survived] verdict=Ok(())';

test('child-frame-csp accepts only its exact positive record on both platforms', () => {
	for (const [platform, stdout] of [
		['linux', 'name of display:    :99\n'],
		['win32', windowsAvailable],
	]) {
		const desktop = processResult({ stdout });
		const { result, calls } = runCase(
			platform,
			cspCase,
			desktop,
			processResult({ stdout: cspPass }),
		);
		assert.equal(result.status, 'passed');
		assert.equal(result.case, cspCase);
		assert.equal(calls.length, 2);
		assert.deepEqual(calls[1].args, ['--case=child-frame-csp']);
		for (const record of [
			childFramePass,
			`${cspPass}\n${cspPass}`,
			cspPass.replace(
				'frame_src_enforcement_observed=true',
				'frame_src_enforcement_observed=false',
			),
			cspPass.replace('FrameSrcEnforced', 'ChildFrameVeto'),
			cspPass.replace('Armed, FrameSrcEnforced', 'FrameSrcEnforced, Armed'),
			cspPass.replace('FrameSrcEnforced, ', ''),
			cspPass.replace('load_starts=1', 'load_starts=2'),
			cspPass
				.replace('load_finishes=1', 'load_finishes=2')
				.replace('Survived]', 'Survived, PostVetoLoadFinished]'),
			cspPass.replace('Ok(())', 'Err("unexpected child destination asset response")'),
			cspPass.replace(
				'original_ephemeral_memory_survived=true',
				'original_ephemeral_memory_survived=false',
			),
		]) {
			const child = processResult({ stdout: record });
			assert.equal(
				runCase(platform, cspCase, desktop, child).result.status,
				'invalid-evidence',
				record,
			);
		}
		assert.equal(
			runCase(platform, childFrameCase, desktop, processResult({ stdout: cspPass })).result.status,
			'invalid-evidence',
		);
	}
});

test('the Windows child-frame failure from run 49210221748 remains a failure', () => {
	const stdout =
		'case=child-frame child_frame_veto_observed=false original_ephemeral_memory_survived=false ' +
		'load_starts=1 load_finishes=1 order=[Navigation, LoadStarted, LoadFinished, Armed] verdict=Err("unexpected child destination asset response")';
	const desktop = processResult({ stdout: windowsAvailable });
	for (const selectedCase of [childFrameCase, cspCase]) {
		const failed = runCase('win32', selectedCase, desktop, processResult({ status: 1, stdout }));
		assert.equal(failed.result.status, 'probe-failed');
		const zeroExit = runCase('win32', selectedCase, desktop, processResult({ stdout }));
		assert.equal(zeroExit.result.status, 'invalid-evidence');
	}
});

test('enrollment selectors require their own complete, exact native evidence', () => {
	const initial = 'Navigation, LoadStarted, LoadFinished';
	const positive = 'Ready, ChallengeIssued, ChallengeAccepted';
	for (const [name, order] of [
		['enrollment-startup', `${initial}, ${positive}`],
		['enrollment-early', `${initial}, EarlyBusy, ${positive}`],
		['enrollment-duplicate', `${initial}, ${positive}, DuplicateRefused, DuplicateConfirmed`],
		[
			'enrollment-replacement',
			`${initial}, ReplacementRequested, ReplacementNavigation, ReplacementLoadStarted, ReplacementLoadFinished, ReplacementRefused, ReplacementConfirmed`,
		],
	]) {
		const record = `case=${name} order=[${order}] verdict=Ok(())`;
		const incomplete = order.slice(0, order.lastIndexOf(', '));
		const wrongCase = name === 'enrollment-startup' ? 'enrollment-early' : 'enrollment-startup';
		for (const [stdout, exitCode, status] of [
			[`${record}\r\n`, 0, 'passed'],
			[`case=${name} order=[${incomplete}] verdict=Ok(())`, 0, 'invalid-evidence'],
			[
				record.replace('LoadStarted, LoadFinished', 'LoadFinished, LoadStarted'),
				0,
				'invalid-evidence',
			],
			[record.replace('] verdict=', ', LoadFinished] verdict='), 0, 'invalid-evidence'],
			[record.replace(name, wrongCase), 0, 'invalid-evidence'],
			[record.replace('Ok(())', 'Err("unexpected report")'), 0, 'invalid-evidence'],
			[`${record}\n${record}`, 0, 'invalid-evidence'],
			[`${record} `, 0, 'invalid-evidence'],
			[pass, 0, 'invalid-evidence'],
			['', 0, 'invalid-evidence'],
			[record, 1, 'probe-failed'],
		]) {
			const { result, calls } = runCase(
				'linux',
				name,
				processResult({ stdout: 'name of display:    :99\n' }),
				processResult({ stdout, status: exitCode }),
			);
			assert.equal(result.status, status, `${name}: ${JSON.stringify(stdout)} (exit ${exitCode})`);
			assert.equal(result.exitCode, status === 'invalid-evidence' ? 4 : exitCode);
			assert.deepEqual(calls[1].args, [`--case=${name}`]);
		}
	}
});

test('Linux policy denial requires explicit ignore and a clean observation, not silence', () => {
	const selectedCase = 'linux-policy-installation-denial';
	const preflight = processResult({ stdout: 'name of display:    :99\n' });
	const record =
		'case=linux-policy-installation-denial order=[BootstrapCommitted, BootstrapFinished, PolicyInstalled, UnexpectedEntryRequested, DirectUnexpectedNavigation, DirectIgnoreApplied, ObservationComplete] verdict=Ok(())';
	const runDenial = (child) => runCase('linux', selectedCase, preflight, processResult(child));
	const { result, calls } = runDenial({ stdout: `${record}\n` });
	assert.equal(result.status, 'passed');
	assert.equal(result.exitCode, 0);
	assert.deepEqual(calls[1].args, ['--case=linux-policy-installation-denial']);

	for (const stdout of [
		'',
		` ${record}`,
		`${record} `,
		`${record}\n ${record}`,
		`${record}\ncase=linux-policy-installation verdict=Err("unexpected load")`,
		record.replace('DirectIgnoreApplied, ', ''),
		record.replace('DirectUnexpectedNavigation, ', ''),
		record.replace(', ObservationComplete', ''),
		record.replace(
			'PolicyInstalled, UnexpectedEntryRequested',
			'UnexpectedEntryRequested, PolicyInstalled',
		),
		record.replace('ObservationComplete', 'DirectMainResource, ObservationComplete'),
		record.replace('ObservationComplete', 'WorkspaceCommitted, ObservationComplete'),
		record.replace('Ok(())', 'Err("native deadline exceeded")'),
		record.replace(selectedCase, 'linux-policy-installation'),
	]) {
		assert.equal(runDenial({ stdout }).result.status, 'invalid-evidence', JSON.stringify(stdout));
	}
	assert.equal(runDenial({ stdout: record, stderr: record }).result.status, 'invalid-evidence');
	assert.equal(runDenial({ stdout: record, status: 1 }).result.status, 'probe-failed');
	assert.equal(
		runDenial({ error: 'spawnSync ETIMEDOUT', status: null }).result.status,
		'runner-error',
	);

	for (const platform of ['darwin', 'win32']) {
		const unsupported = runCase(platform, selectedCase);
		assert.match(unsupported.result.reason, /requires Linux with WebKitGTK/);
		assert.deepEqual(unsupported.calls, []);
	}
	const nearMatch = runCase('linux', `${selectedCase}-extra`);
	assert.equal(nearMatch.result.status, 'runner-error');
	assert.deepEqual(nearMatch.calls, []);
});

test('Linux policy installation requires both direct decisions and an exact isolated trace', () => {
	const selectedCase = 'linux-policy-installation';
	const preflight = processResult({ stdout: 'name of display:    :99\n' });
	const record =
		'case=linux-policy-installation order=[BootstrapCommitted, BootstrapFinished, PolicyInstalled, WorkspaceRequested, DirectNavigation, DirectMainResource, WorkspaceCommitted, WorkspaceFinished, ObservationComplete] verdict=Ok(())';
	const runPolicy = (stdout, status = 0) =>
		runCase('linux', selectedCase, preflight, processResult({ stdout, status }));
	const { result, calls } = runPolicy(`${record}\n`);
	assert.equal(result.status, 'passed');
	assert.equal(result.exitCode, 0);
	assert.deepEqual(calls[1].args, ['--case=linux-policy-installation']);
	const failed = runPolicy(record, 1);
	assert.equal(failed.result.status, 'probe-failed');
	assert.equal(failed.result.exitCode, 1);
	for (const invalid of [
		'',
		`${record}\n${record}`,
		`${record}\n${pass}`,
		` ${record}`,
		`${record} `,
		`${record} extra=true`,
		record.replace('Ok(())', 'Err("incomplete evidence")'),
		record.replace(selectedCase, 'enrollment-startup'),
		record.replace('DirectNavigation, ', ''),
		record.replace('DirectMainResource, ', ''),
		record.replace('PolicyInstalled, WorkspaceRequested', 'WorkspaceRequested, PolicyInstalled'),
		record.replace('WorkspaceFinished, ', 'WorkspaceFinished, WorkspaceFinished, '),
		record.replace(', ObservationComplete', ''),
		pass,
	]) {
		const { result } = runPolicy(invalid);
		assert.equal(result.status, 'invalid-evidence', JSON.stringify(invalid));
		assert.equal(result.exitCode, 4);
	}
	for (const platform of ['darwin', 'win32']) {
		const unsupported = runCase(platform, selectedCase);
		assert.equal(unsupported.result.status, 'runner-error');
		assert.equal(unsupported.result.exitCode, 4);
		assert.match(unsupported.result.reason, /requires Linux with WebKitGTK/);
		assert.deepEqual(unsupported.calls, []);
	}
});

test('Linux status requires positive waiting evidence, one connect and a successful callback', () => {
	const selectedCase = 'linux-status-readiness';
	const preflight = processResult({ stdout: 'name of display:    :99\n' });
	const runStatus = (child) => runCase('linux', selectedCase, preflight, processResult(child));
	for (const order of [
		'EvaluationCompleted, ConnectReceived',
		'ConnectReceived, EvaluationCompleted',
	]) {
		const record =
			`case=${selectedCase} order=[BootstrapCommitted, BootstrapFinished, PolicyInstalled, WorkspaceRequested, ` +
			`DirectNavigation, DirectMainResource, WorkspaceCommitted, WorkspaceFinished, WaitingWithZeroAttempts, SignalRequested, ${order}, ObservationComplete] verdict=Ok(())`;
		const { result, calls } = runStatus({ stdout: record });
		assert.equal(result.status, 'passed');
		assert.deepEqual(calls[1].args, ['--case=linux-status-readiness']);
		for (const stdout of [
			'',
			`${record}\n ${record}`,
			record.replace('WaitingWithZeroAttempts, ', ''),
			record.replace(`SignalRequested, ${order}`, `${order}, SignalRequested`),
			record.replace('ConnectReceived', 'ConnectReceived, ConnectReceived'),
			record.replace('EvaluationCompleted', 'EvaluationFailed'),
			record.replace(', ObservationComplete', ''),
		]) {
			assert.equal(runStatus({ stdout }).result.status, 'invalid-evidence');
		}
		assert.equal(runStatus({ stdout: record, stderr: record }).result.status, 'invalid-evidence');
		assert.equal(runStatus({ stdout: record, status: 1 }).result.status, 'probe-failed');
	}
	for (const platform of ['darwin', 'win32']) {
		const unsupported = runCase(platform, selectedCase);
		assert.match(unsupported.result.reason, /requires Linux with WebKitGTK/);
		assert.deepEqual(unsupported.calls, []);
	}
});
