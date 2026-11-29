import { fileURLToPath } from 'node:url';
import path from 'node:path';

/** Strict descendant check using the filesystem platform's path rules.
 * @param {string} directory
 * @param {string} filename
 * @param {typeof path.posix} [paths]
 */
export function isWithinDirectory(directory, filename, paths = path) {
	const relative = paths.relative(directory, filename);
	return (
		relative !== '' &&
		relative !== '..' &&
		!relative.startsWith(`..${paths.sep}`) &&
		!paths.isAbsolute(relative)
	);
}

/** @param {string} filename */
export function normalizePath(filename) {
	return filename.replaceAll('\\', '/');
}

/** Vite accepts forward-slash filesystem imports, including Windows drive paths.
 * @param {URL} url
 * @param {{windows?: boolean}} [options]
 */
export function fileImportSpecifier(url, options) {
	return normalizePath(fileURLToPath(url, options));
}
