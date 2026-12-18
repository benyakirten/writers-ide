// Evaluated once by WebKitGTK. Keep bit order in sync with FRONTEND_CHECKPOINT_LABELS.
(() => {
	const root = document.documentElement;
	const checkpoints = [
		root?.hasAttribute('data-managed-startup-route'),
		root?.hasAttribute('data-managed-startup-client'),
		root?.hasAttribute('data-managed-startup-preflight-refused'),
		root?.hasAttribute('data-managed-startup-invoke'),
		root?.hasAttribute('data-managed-startup-invoke-rejected'),
		document.querySelector('.main-container > main.main') !== null,
	];
	return checkpoints.reduce((mask, present, index) => mask | (present ? 1 << index : 0), 0);
})();
