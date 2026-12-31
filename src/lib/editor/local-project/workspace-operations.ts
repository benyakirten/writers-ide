import * as desktop from './project';
import type { CaptureState } from './capture-state';

// Private to the isolated workspace. Never fall back to a desktop command for a missing operation.
export interface FixtureWriter {
	openProject(): Promise<desktop.ProjectOutline>;
	initialChapterId(): string;
	readChapter: typeof desktop.readChapter;
	recordProjectHistory: typeof desktop.recordProjectHistory;
	moveProjectHistory: typeof desktop.moveProjectHistory;
	closeProject: typeof desktop.closeProject;
	observe(state: CaptureState): void;
	holdRecording?(flush: () => void): boolean;
}

function unsupported(): never {
	throw new Error('Unsupported fixture operation');
}

export function workspaceOperations(writer?: FixtureWriter) {
	if (!writer) {
		return desktop;
	}
	return {
		openProject: writer.openProject,
		readChapter: writer.readChapter,
		recordProjectHistory: writer.recordProjectHistory,
		moveProjectHistory: writer.moveProjectHistory,
		closeProject: writer.closeProject,
		readFileUpdateInterval: async () => null,
		checkProjectSave: unsupported,
		createProject: unsupported,
		finishExit: unsupported,
		previewProjectHistory: unsupported,
		readProjectHistory: unsupported,
		saveProject: unsupported,
		saveProjectHistory: unsupported,
		setFileUpdateInterval: unsupported,
	};
}
