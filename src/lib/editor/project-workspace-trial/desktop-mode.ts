export function isDesktopSaveTrial(): boolean {
	return (
		typeof window !== 'undefined' && Reflect.get(window, '__writersIdeProjectSaveTrial') === true
	);
}
