export function isDesktopSaveTrial(): boolean {
	return (
		typeof window !== 'undefined' && Reflect.get(window, '__writersIdeProjectSaveTrial') === true
	);
}

export function isDesktopReopenTrial(): boolean {
	return isDesktopSaveTrial() && Reflect.get(window, '__writersIdeProjectReopenTrial') === true;
}
