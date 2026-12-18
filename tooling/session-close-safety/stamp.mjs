import { copyFile } from 'node:fs/promises';

// The inert entry also identifies the dedicated, packaged frontend build.
await copyFile(
	new URL('./startup-bootstrap.html', import.meta.url),
	new URL('../../build-close-safety/startup-bootstrap.html', import.meta.url),
);
