import { copyFile } from 'node:fs/promises';

// The inert bootstrap identifies the dedicated, packaged frontend build.
const assets = ['startup-bootstrap.html', 'close-status.html', 'close-status.js'];
await Promise.all(
	assets.map((asset) =>
		copyFile(
			new URL(asset, import.meta.url),
			new URL(`../../build-close-safety/${asset}`, import.meta.url),
		),
	),
);
