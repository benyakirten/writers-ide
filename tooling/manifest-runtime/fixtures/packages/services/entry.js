// Explicit trusted fixture import only. No feature starts during module evaluation.
/** @param {import('@writers-ide/plugins').FrontendContext<unknown>} context */
export function activate(context) {
	if (context.identity.componentId === 'global') {
		context.apis.provide({ id: 'fixture/global', major: 1 }, () => ({ read: () => 'global' }));
	} else if (context.identity.componentId === 'editor') {
		context.apis.provide({ id: 'fixture/read', major: 1 }, () => ({
			read: () => context.identity.projectOpeningId,
		}));
		/** @type {import('@writers-ide/plugins').PluginCommand<unknown, string, unknown, string>['args']} */
		const stringSchema = {
			'~standard': {
				version: 1,
				vendor: 'manifest-runtime-fixture',
				validate: (value) =>
					typeof value === 'string' ? { value } : { issues: [{ message: 'Expected string' }] },
			},
		};
		context.contributions.command({
			id: 'read',
			name: 'Read fixture value',
			contract: { id: 'fixture/read-command', major: 1, args: stringSchema, result: stringSchema },
			execute: (value) => value,
		});
	}
}
