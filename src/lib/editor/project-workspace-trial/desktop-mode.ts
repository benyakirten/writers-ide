export function isDesktopSaveTrial(): boolean {
	return (
		typeof window !== 'undefined' && Reflect.get(window, '__writersIdeProjectSaveTrial') === true
	);
}

export function isDesktopReopenTrial(): boolean {
	return isDesktopSaveTrial() && Reflect.get(window, '__writersIdeProjectReopenTrial') === true;
}

export function isGitCatalogTrial(): boolean {
	return isDesktopSaveTrial() && Reflect.get(window, '__writersIdeGitCatalogTrial') === true;
}

export function isGitCatalogEditTrial(): boolean {
	return isGitCatalogTrial() && Reflect.get(window, '__writersIdeGitCatalogEditTrial') === true;
}

export function isGitEditTrial(): boolean {
	return isDesktopSaveTrial() && Reflect.get(window, '__writersIdeGitEditTrial') === true;
}

export function isGitInspectTrial(): boolean {
	return isDesktopSaveTrial() && Reflect.get(window, '__writersIdeGitInspectTrial') === true;
}

export function isDesktopManualTrial(): boolean {
	return isDesktopSaveTrial() && Reflect.get(window, '__writersIdeProjectManualTrial') === true;
}

export function isDesktopResumeTrial(): boolean {
	return isDesktopSaveTrial() && Reflect.get(window, '__writersIdeProjectResumeTrial') === true;
}
