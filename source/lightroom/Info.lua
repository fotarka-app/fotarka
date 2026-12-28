return {
	LrSdkVersion = 6.0,
	LrSdkMinimumVersion = 5.0,
	LrToolkitIdentifier = 'local.fotarka.lightroom',
	LrPluginName = 'Fotarka',
	LrLibraryMenuItems = {
		{ title = 'Archive the chosen photos...', file = 'Archive.lua', enabledWhen = 'photosAvailable' },
		{ title = 'Bring the chosen photos back', file = 'BringBack.lua', enabledWhen = 'photosAvailable' },
	},
	VERSION = { major = 1, minor = 0, revision = 0 },
}
