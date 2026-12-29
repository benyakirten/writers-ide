export const BUNDLED_WORD_PROCESSING_IDENTITY = Object.freeze({
	packageId: '@writers-ide/word-processing',
	componentId: 'editor',
});

export const BUNDLED_BASIC_MENU_IDENTITY = Object.freeze({
	packageId: '@writers-ide/basic-menu',
	componentId: 'toolbar',
});

export const BUNDLED_PROJECT_OUTLINE_IDENTITY = Object.freeze({
	packageId: '@writers-ide/project-outline',
	componentId: 'outline',
});

export const BUNDLED_PROJECT_OUTLINE_ENTRY = 'bundled-project-outline';
export const BUNDLED_PROJECT_OUTLINE_TOOLBAR = 'project-outline';
export const BUNDLED_PROJECT_OUTLINE_PLACEMENT_ID =
	'component:' +
	JSON.stringify([
		BUNDLED_PROJECT_OUTLINE_IDENTITY.packageId,
		BUNDLED_PROJECT_OUTLINE_IDENTITY.componentId,
		'toolbar',
		BUNDLED_PROJECT_OUTLINE_TOOLBAR,
		null,
	]);

export const BUNDLED_INSERT_ELEMENTS_IDENTITY = Object.freeze({
	packageId: '@writers-ide/insert-elements',
	componentId: 'elements',
});

export const BUNDLED_INSERT_ELEMENTS_ENTRY = 'bundled-insert-elements';

export const BUNDLED_TRIAL_COMMIT_HISTORY_IDENTITY = Object.freeze({
	packageId: '@writers-ide/commit-history',
	componentId: 'history',
});

export const BUNDLED_TRIAL_COMMIT_HISTORY_ENTRY = 'bundled-trial-commit-history';
export const BUNDLED_TRIAL_COMMIT_HISTORY_TOOLBAR = 'commit-history';
export const BUNDLED_TRIAL_COMMIT_HISTORY_PLACEMENT_ID =
	'component:' +
	JSON.stringify([
		BUNDLED_TRIAL_COMMIT_HISTORY_IDENTITY.packageId,
		BUNDLED_TRIAL_COMMIT_HISTORY_IDENTITY.componentId,
		'toolbar',
		BUNDLED_TRIAL_COMMIT_HISTORY_TOOLBAR,
		null,
	]);

export const BUNDLED_PROJECT_FILE_UPDATE_IDENTITY = Object.freeze({
	packageId: '@writers-ide/project-file-update-scheduler',
	componentId: 'scheduler',
});

export const BUNDLED_PROJECT_FILE_UPDATE_ENTRY = 'bundled-project-file-update-scheduler';

export const BUNDLED_REVISION_HISTORY_IDENTITY = Object.freeze({
	packageId: '@writers-ide/revision-history',
	componentId: 'history',
});
export const BUNDLED_REVISION_HISTORY_ENTRY = 'bundled-revision-history';
export const BUNDLED_REVISION_HISTORY_TOOLBAR = 'revision-history';
export const BUNDLED_REVISION_HISTORY_PLACEMENT_ID =
	'component:' +
	JSON.stringify([
		BUNDLED_REVISION_HISTORY_IDENTITY.packageId,
		BUNDLED_REVISION_HISTORY_IDENTITY.componentId,
		'toolbar',
		BUNDLED_REVISION_HISTORY_TOOLBAR,
		null,
	]);

export const BUNDLED_BASIC_MENU_PLACEMENT_ID =
	'component:' +
	JSON.stringify([
		BUNDLED_BASIC_MENU_IDENTITY.packageId,
		BUNDLED_BASIC_MENU_IDENTITY.componentId,
		'toolbar',
		'basic-menu',
		null,
	]);
