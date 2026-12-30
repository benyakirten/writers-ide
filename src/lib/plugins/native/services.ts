import type { ExternalLinks, NativeServices, ProjectFiles } from '@writers-ide/plugins/native';
import { ack, type attachment, page, read } from './replies';
import { subscribe } from './subscription';
import { argument, exchange, failure, type NativePort } from './transport';

export function bindServices(
	port: NativePort,
	binding: ReturnType<typeof attachment>,
	lifetime: AbortController,
): NativeServices {
	const { credential } = binding;
	let sequence = 0n;

	function begin(signal?: AbortSignal) {
		if (lifetime.signal.aborted) {
			throw failure(port, 'revoked');
		}
		if (signal?.aborted) {
			throw failure(port, 'cancelled');
		}
		sequence++;
		const requestId = sequence.toString();
		const identity = { credential, requestId };

		function control(op: 'cancel' | 'dispose'): void {
			// Local settlement never waits for best-effort cleanup.
			void exchange(port, 'plugin_control', { op, ...identity }, ack).catch(() => {});
		}

		function watch(stop: (reason: 'cancelled' | 'revoked') => void) {
			const cancel = () => stop('cancelled');
			const revoke = () => stop('revoked');
			signal?.addEventListener('abort', cancel, { once: true });
			lifetime.signal.addEventListener('abort', revoke, { once: true });
			return () => {
				signal?.removeEventListener('abort', cancel);
				lifetime.signal.removeEventListener('abort', revoke);
			};
		}
		return { identity, control, watch };
	}

	function call<T>(
		fields: Record<string, string>,
		decode: (value: unknown) => T,
		signal?: AbortSignal,
	) {
		const { identity, control, watch } = begin(signal);
		const pending = Promise.withResolvers<T>();
		const unwatch = watch((reason) => {
			unwatch();
			pending.reject(failure(port, reason));
			if (reason === 'cancelled') {
				control('cancel');
			}
		});
		const result = exchange(port, 'plugin_request', { ...fields, ...identity }, decode);
		void result.then(
			(value) => {
				unwatch();
				pending.resolve(value);
			},
			(error) => {
				unwatch();
				pending.reject(error);
				if (error.code === 'revoked') {
					lifetime.abort();
				}
			},
		);
		return pending.promise;
	}

	const projectFiles: ProjectFiles = {
		async read(path, options) {
			return call({ op: 'read', path: argument(port, path) }, read, options?.signal);
		},
		async queryIndex(directory, options) {
			const fields: Record<string, string> = {
				op: 'queryIndex',
				directory: argument(port, directory),
			};
			const after = options?.after;
			if (after !== undefined) {
				fields.after = argument(port, after);
			}
			return call(fields, page, options?.signal);
		},
		async subscribeIndex(listener, options) {
			if (typeof listener !== 'function') {
				throw failure(port, 'invalid-input');
			}
			const call = begin(options?.signal);
			return subscribe(port, call, listener, lifetime);
		},
	};
	const externalLinks: ExternalLinks = {
		async open(url, options) {
			return call({ op: 'open', url: argument(port, url, 8 * 1024) }, ack, options?.signal);
		},
	};
	return Object.freeze({
		projectFiles: binding.projectFiles ? Object.freeze(projectFiles) : null,
		externalLinks: binding.externalLinks ? Object.freeze(externalLinks) : null,
	});
}
