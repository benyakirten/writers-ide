import { describe, expect, expectTypeOf, it, vi } from 'vitest';
import { runInNewContext } from 'node:vm';
import {
	CommandInvocationError,
	definePluginApi,
	definePluginCommand,
	isCommandInvocationError,
} from '@writers-ide/plugins';
import { isNativeServiceError, type NativeErrorCode } from '@writers-ide/plugins/native';
import nativeErrors from './native-errors.test.json';

const undefinedSchema = {
	'~standard': {
		version: 1 as const,
		vendor: 'test',
		validate: vi.fn((_value: unknown) => ({ value: undefined })),
		types: undefined as { input: undefined; output: undefined } | undefined,
	},
};

describe('definePluginApi', () => {
	it('freezes an exact API identity without normalizing it', () => {
		const identity = { id: ' Example.API ', major: 2 };
		const api = definePluginApi(identity);
		expect(api).toEqual(identity);
		expect(api).not.toBe(identity);
		expect(Object.isFrozen(api)).toBe(true);
		expect(definePluginApi({ id: 'é'.repeat(128), major: 1 }).id).toBe('é'.repeat(128));
	});

	it.each(['', ' \t\n', 'é'.repeat(129), 'x'.repeat(257)])('rejects invalid API ID %j', (id) => {
		expect(() => definePluginApi({ id, major: 1 })).toThrow('Plugin API ID');
	});

	it.each([0, -1, 1.5, NaN, Infinity, Number.MAX_SAFE_INTEGER + 1])(
		'rejects invalid API major %s',
		(major) => {
			expect(() => definePluginApi({ id: 'test.api', major })).toThrow('positive safe integer');
		},
	);
});

describe('definePluginCommand', () => {
	it('freezes a descriptor without executing or freezing its validators', () => {
		const descriptor = {
			id: ' Example.Action ',
			major: 1,
			args: undefinedSchema,
			result: undefinedSchema,
		};
		const command = definePluginCommand(descriptor);
		expect(command).not.toBe(descriptor);
		expect(command).toEqual(descriptor);
		expect(Object.isFrozen(command)).toBe(true);
		expect(command.args).toBe(undefinedSchema);
		expect(command.result).toBe(undefinedSchema);
		expect(Object.isFrozen(undefinedSchema)).toBe(false);
		expect(undefinedSchema['~standard'].validate).not.toHaveBeenCalled();
	});

	it.each(['', ' \t\n', 'é'.repeat(129)])('rejects invalid contract ID %j', (id) => {
		expect(() =>
			definePluginCommand({ id, major: 1, args: undefinedSchema, result: undefinedSchema }),
		).toThrow();
	});

	it('uses UTF-8 bytes without normalizing valid IDs', () => {
		const id = 'é'.repeat(128);
		expect(
			definePluginCommand({ id, major: 1, args: undefinedSchema, result: undefinedSchema }).id,
		).toBe(id);
	});

	it.each([0, -1, 1.5, NaN, Infinity, Number.MAX_SAFE_INTEGER + 1])(
		'rejects invalid major %s',
		(major) => {
			expect(() =>
				definePluginCommand({ id: 'test', major, args: undefinedSchema, result: undefinedSchema }),
			).toThrow();
		},
	);
});

const commandCodes = [
	'cancelled',
	'revoked',
	'unavailable',
	'invalid-reference',
	'contract-mismatch',
	'invalid-arguments',
	'invalid-result',
	'limit-exceeded',
	'execution-failed',
];
const nativeCodes = [
	'revoked',
	'cancelled',
	'deadline-exceeded',
	'permission-denied',
	'invalid-input',
	'unavailable',
	'not-found',
	'file-changed',
	'limit-exceeded',
	'unsupported-entry',
	'io',
] as const;

it('matches the native error union and guard to the version 1 wire fixture', () => {
	expectTypeOf<NativeErrorCode>().toEqualTypeOf<(typeof nativeCodes)[number]>();
	const expected = nativeCodes.map((code) => ({ v: 1, code }));
	expect(nativeErrors).toStrictEqual(expected);
	for (const record of nativeErrors) {
		expect(isNativeServiceError(record)).toBe(false);
		const error = Object.assign(new Error('failure'), { code: record.code });
		expect(isNativeServiceError(error)).toBe(true);
	}
});

for (const [name, guard, codes] of [
	['command', isCommandInvocationError, commandCodes],
	['native', isNativeServiceError, nativeCodes],
] as const) {
	describe(`${name} error recognition`, () => {
		it.each(codes)('recognizes standard Errors with supported code %s', (code) => {
			expect(
				guard(Object.assign(new Error('failure'), { code, diagnosticId: 'test-diagnostic' })),
			).toBe(true);
			expect(
				guard(Object.assign(new TypeError('failure'), { code, diagnosticId: 'test-diagnostic' })),
			).toBe(true);
		});

		it('recognizes Errors from another JavaScript realm', () => {
			const error: unknown = runInNewContext(
				'Object.assign(new Error("failure"), { code, diagnosticId: "test-diagnostic" })',
				{
					code: codes[0],
				},
			);
			expect(error).not.toBeInstanceOf(Error);
			expect(guard(error)).toBe(true);
		});

		it('rejects unrelated values without throwing', () => {
			const revoked = Proxy.revocable({}, {});
			revoked.revoke();
			const throwingCode = Object.defineProperty(new Error('failure'), 'code', {
				get() {
					throw new Error('getter');
				},
			});
			for (const value of [
				undefined,
				null,
				true,
				1,
				'cancelled',
				Symbol('error'),
				{},
				{ name: 'Error', message: 'failure', code: 'cancelled' },
				new Error('failure'),
				Object.assign(new Error('failure'), { code: 1 }),
				Object.assign(new Error('failure'), { code: 'unknown' }),
				revoked.proxy,
				throwingCode,
			]) {
				expect(guard(value)).toBe(false);
			}
		});
	});
}

describe('CommandInvocationError', () => {
	it('is an exported Error subclass with required diagnostic metadata', () => {
		const error = new CommandInvocationError('invalid-arguments', 'Invalid arguments.', 'diag-1');
		expect(error).toBeInstanceOf(Error);
		expect(error).toBeInstanceOf(CommandInvocationError);
		expect(error.name).toBe('CommandInvocationError');
		expect(error.message).toBe('Invalid arguments.');
		expect(error.code).toBe('invalid-arguments');
		expect(error.diagnosticId).toBe('diag-1');
		expect(typeof error.stack).toBe('string');
		expect(isCommandInvocationError(error)).toBe(true);
	});

	it('requires string diagnostic metadata without trusting its provenance', () => {
		for (const diagnosticId of [undefined, null, 1, {}]) {
			expect(
				isCommandInvocationError(
					Object.assign(new Error(), {
						code: 'cancelled',
						diagnosticId,
					}),
				),
			).toBe(false);
		}
		const getter = Object.defineProperty(new Error(), 'diagnosticId', {
			get() {
				throw new Error('private');
			},
		});
		Object.assign(getter, { code: 'cancelled' });
		expect(isCommandInvocationError(getter)).toBe(false);
		expect(
			isCommandInvocationError(
				Object.assign(new Error(), {
					code: 'cancelled',
					diagnosticId: 'forged',
				}),
			),
		).toBe(true);
	});
});

it('keeps command-only and native-only error codes separate', () => {
	expect(isNativeServiceError(Object.assign(new Error(), { code: 'execution-failed' }))).toBe(
		false,
	);
	expect(isCommandInvocationError(Object.assign(new Error(), { code: 'io' }))).toBe(false);
});
