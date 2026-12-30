import { runInNewContext } from 'node:vm';
import { invoke, isTauri } from '@tauri-apps/api/core';
import checkpointScript from '../../../../tooling/session-close-safety/frontend-checkpoint.js?raw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { requireManagedWorkspace } from './session-startup-client';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(), isTauri: vi.fn() }));

const ipc = vi.mocked(invoke);
const receiverName = '__writersIdeSessionStartup';
const owner = { service: '1'.repeat(32), document: '2'.repeat(32) };
const challenge = '3'.repeat(32);

function response(kind: 'attached' | 'state', document = owner.document): string {
	return JSON.stringify({
		version: 1,
		body: {
			kind,
			state: {
				owner: { ...owner, document },
				generation: '0',
				close: null,
				fenced: false,
				release: null,
				managedStartsAllowed: true,
				nativeFinalizationPending: false,
			},
		},
	});
}

function serveStartup(busy: boolean, confirmedDocument = owner.document): string[] {
	const seen: string[] = [];
	ipc.mockImplementation(async (command, args) => {
		const { operation, owner: sentOwner } = JSON.parse((args as { raw: string }).raw);
		seen.push(operation.kind);
		switch (operation.kind) {
			case 'enroll': {
				expect(command).toBe('session_startup_workspace');
				if (busy && seen.length === 1) {
					return '{"version":1,"kind":"refused","code":"busy"}';
				}
				const receive = Reflect.get(window, receiverName);
				expect(receive('0'.repeat(32))).toBeUndefined();
				receive(operation.marker)(challenge);
				return '{"version":1,"kind":"enrolled"}';
			}
			case 'acknowledge':
				expect(operation.challenge).toBe(challenge);
				return '{"version":1,"kind":"ready"}';
			case 'attach':
				expect(command).toBe('session_close_workspace');
				expect(sentOwner).toBeUndefined();
				return response('attached');
			case 'read':
				expect(sentOwner).toEqual(owner);
				return response('state', confirmedDocument);
			default:
				throw new Error('Unexpected command');
		}
	});
	return seen;
}

describe('managed workspace startup client', () => {
	beforeEach(() => {
		vi.resetAllMocks();
		vi.mocked(isTauri).mockReturnValue(true);
		vi.spyOn(console, 'info').mockImplementation(() => {});
	});

	afterEach(() => {
		vi.restoreAllMocks();
		for (const marker of ['route', 'client', 'preflight-refused', 'invoke', 'invoke-rejected']) {
			document.documentElement.removeAttribute(`data-managed-startup-${marker}`);
		}
		expect(Reflect.has(window, receiverName)).toBe(false);
	});

	it('retries only Busy and requires proof, attach and an exact read', async () => {
		const seen = serveStartup(true);
		await requireManagedWorkspace(window, new AbortController().signal);
		expect(seen).toEqual(['enroll', 'enroll', 'acknowledge', 'attach', 'read']);
		const calls = vi.mocked(console.info).mock.calls;
		const enrollInvokes = calls.filter(
			([label]) => label === 'session-startup-diagnostic:v1:frontend:enroll:invoke',
		);
		expect(enrollInvokes).toHaveLength(1);
		expect(console.info).toHaveBeenCalledWith('session-startup-diagnostic:v1:frontend:enroll:busy');
	});

	it('samples route, loaded client and shell independently of IPC', () => {
		const snapshot = () => runInNewContext(checkpointScript, { document });
		expect(snapshot()).toBe(0);
		document.documentElement.setAttribute('data-managed-startup-route', '');
		expect(snapshot()).toBe(1);
		document.documentElement.setAttribute('data-managed-startup-client', '');
		expect(snapshot()).toBe(3);
		const shell = document.createElement('div');
		shell.className = 'main-container';
		const main = document.createElement('main');
		main.className = 'main';
		shell.append(main);
		document.body.append(shell);
		try {
			expect(snapshot()).toBe(35);
		} finally {
			shell.remove();
		}
		expect(ipc).not.toHaveBeenCalled();
	});

	it('reports an invoke rejection without logging its value', async () => {
		const refusal = new Error('arbitrary native error');
		ipc.mockImplementation(async () => {
			expect(runInNewContext(checkpointScript, { document })).toBe(8);
			throw refusal;
		});
		await expect(requireManagedWorkspace(window, new AbortController().signal)).rejects.toBe(
			refusal,
		);
		expect(runInNewContext(checkpointScript, { document })).toBe(24);
		expect(vi.mocked(console.info).mock.calls).toEqual([
			['session-startup-diagnostic:v1:frontend:client:entered'],
			['session-startup-diagnostic:v1:frontend:enroll:invoke'],
			['session-startup-diagnostic:v1:frontend:enroll:rejected'],
			['session-startup-diagnostic:v1:frontend:client:failed'],
		]);
	});

	it('refuses a changed owner even after successful proof', async () => {
		serveStartup(false, '4'.repeat(32));
		await expect(requireManagedWorkspace(window, new AbortController().signal)).rejects.toThrow();
	});

	it.each([
		'{"version":2,"kind":"enrolled"}',
		'{"version":1,"kind":"refused","code":"unavailable"}',
		'{"version":1,"kind":"enrolled","challenge":"not-a-reply-field"}',
	])('fails closed on %s', async (raw) => {
		ipc.mockResolvedValue(raw);
		await expect(requireManagedWorkspace(window, new AbortController().signal)).rejects.toThrow();
		expect(ipc).toHaveBeenCalledTimes(1);
	});

	it('does not attach if an in-flight enrollment loses its owner', async () => {
		const request = Promise.withResolvers<string>();
		ipc.mockReturnValue(request.promise);
		const controller = new AbortController();
		const start = requireManagedWorkspace(window, controller.signal);
		controller.abort();
		await expect(start).rejects.toThrow();
		request.resolve('{"version":1,"kind":"enrolled"}');
		await request.promise;
		expect(ipc).toHaveBeenCalledTimes(1);
	});

	it('rejects browser startup without invoking anything', async () => {
		vi.mocked(isTauri).mockReturnValue(false);
		await expect(requireManagedWorkspace(window, new AbortController().signal)).rejects.toThrow();
		expect(ipc).not.toHaveBeenCalled();
		expect(runInNewContext(checkpointScript, { document })).toBe(4);
	});
});
