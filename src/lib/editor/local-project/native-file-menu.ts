import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

type Availability = { pick: boolean; save: boolean; close: boolean };

export interface NativeFileMenu {
	update(availability: Availability): void;
	dispose(): void;
}

export function attachNativeFileMenu(
	select: (action: unknown) => void,
	startupResult: (ready: boolean) => void,
): NativeFileMenu {
	let unlisten: UnlistenFn | undefined;
	let disposed = false;
	let ready = false;
	let publishing = false;
	let pending: Availability | undefined;

	async function publish(): Promise<void> {
		if (publishing || !unlisten) {
			return;
		}
		publishing = true;
		try {
			// Keep only the latest state while an update is in flight.
			while (!disposed && pending) {
				const availability = pending;
				pending = undefined;
				try {
					await invoke('local_project_file_menu_state', { availability });
				} catch (error) {
					if (!disposed) {
						console.warn('Could not update the macOS File menu', error);
						if (!ready) {
							startupResult(false);
							return;
						}
					}
					continue;
				}
				if (!disposed && !ready) {
					ready = true;
					startupResult(true);
				}
			}
		} finally {
			publishing = false;
		}
	}

	function onMenuAction({ payload }: { payload: unknown }): void {
		if (!disposed) {
			select(payload);
		}
	}

	void listen('local-project-file-action', onMenuAction, {
		target: { kind: 'WebviewWindow', label: 'main' },
	})
		.then((stop) => {
			if (disposed) {
				stop();
				return;
			}
			// Do not enable items until we can receive their actions.
			unlisten = stop;
			void publish();
		})
		.catch((error: unknown) => {
			if (!disposed) {
				console.warn('Could not listen for macOS File menu actions', error);
				startupResult(false);
			}
		});

	return {
		update(availability) {
			pending = availability;
			void publish();
		},
		dispose() {
			disposed = true;
			pending = undefined;
			unlisten?.();
		},
	};
}
