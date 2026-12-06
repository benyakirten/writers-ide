import {
	defineSveltePresentation,
	type SvelteFrontendContext,
	type SvelteFrontendEntry,
	type SveltePlugin,
	type SveltePluginContext,
} from '@writers-ide/plugins/svelte';
import { WORD_PROCESSING_PLUGIN_ID, wordProcessingApi } from '@writers-ide/word-processing';
import { FormattingService } from './formatting-service.svelte';
import { registerFormattingShortcuts } from './formatting-shortcuts';
import { scopeFormattingService } from './scope-formatting-service';
import BasicMenuHorizontal from './BasicMenuHorizontal.svelte';
import BasicMenuVertical from './BasicMenuVertical.svelte';

function activateFormatting(
	context: SvelteFrontendContext | SveltePluginContext,
	provider: string,
): void {
	const api = context.apis.get(provider, wordProcessingApi);
	if (!api) {
		throw new Error('Required word-processing API unavailable');
	}
	context.own(registerFormattingShortcuts(api));
	const props = { formatting: scopeFormattingService(new FormattingService(api), context) };
	context.contributions.toolbar({
		id: 'basic-menu',
		name: 'Basic Menu',
		horizontal: {
			presentation: defineSveltePresentation(BasicMenuHorizontal, props),
			size: 2,
		},
		vertical: {
			presentation: defineSveltePresentation(BasicMenuVertical, props),
			size: 1,
		},
	});
}

export function createFormattingFrontendEntry(): SvelteFrontendEntry {
	return { activate: (context) => activateFormatting(context, 'editor') };
}

export function createFormattingPlugin(): SveltePlugin {
	return {
		manifest: {
			id: 'writers-ide.formatting',
			version: '0.1.0',
			apiVersion: 1,
			name: 'Basic Menu',
			description: 'Basic text and block formatting toolbar.',
			capabilities: ['contributions.toolbar'],
			dependencies: [
				{
					provider: WORD_PROCESSING_PLUGIN_ID,
					api: wordProcessingApi.id,
					major: wordProcessingApi.major,
				},
			],
		},
		activate: (context) => activateFormatting(context, WORD_PROCESSING_PLUGIN_ID),
	};
}
