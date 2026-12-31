local LrDialogs = import 'LrDialogs'
local LrFileUtils = import 'LrFileUtils'
local LrFunctionContext = import 'LrFunctionContext'
local LrProgressScope = import 'LrProgressScope'
local LrTasks = import 'LrTasks'
local Work = require 'Work'

LrFunctionContext.postAsyncTaskWithContext('Fotarka archive', function(context)
	LrDialogs.attachErrorDialogToFunctionContext(context)
	local paths, photos = Work.chosen(function(p) return LrFileUtils.exists(p) == 'file' end)
	if #paths == 0 then
		LrDialogs.message('Select one or more photos first.', 'Photos whose original is missing or already archived are skipped.', 'info')
		return
	end
	local answer = LrDialogs.confirm('Archive ' .. #paths .. ' photo(s)?',
		'A packed copy of each original is saved next to it and tested. The original only goes to the Recycle Bin if it can be restored exactly.\n\n' ..
		'Ratings, keywords and edits stay in the catalog. Lightroom shows the photos as missing until you bring them back. ' ..
		'With Smart Previews you can still edit them.',
		'Build Smart Previews, then archive', 'Cancel', 'Archive')
	if answer == 'cancel' then return end
	if answer == 'ok' then
		local scope = LrProgressScope { title = 'Building Smart Previews', functionContext = context }
		local failed = 0
		for n, path in ipairs(paths) do
			if scope:isCanceled() then return end
			local photo = photos[path][1]
			local fine = LrTasks.pcall(function()
				if not photo:getRawMetadata('smartPreviewInfo').smartPreviewPath then photo:buildSmartPreview() end
			end)
			if not fine then failed = failed + 1 end
			scope:setPortionComplete(n, #paths)
		end
		scope:done()
		if failed > 0 and LrDialogs.confirm(failed .. ' Smart Preview(s) could not be built.', 'Archive the photos anyway?', 'Archive', 'Cancel') ~= 'ok' then return end
	end
	local got = Work.run('archive', paths)
	if not got then return end
	local done, marked = 0, {}
	for path, message in pairs(got) do
		if message == '' and photos[path] then
			done = done + 1
			for _, p in ipairs(photos[path]) do marked[#marked + 1] = p end
		end
	end
	Work.mark(marked, true)
	Work.report(done, got, 'archived')
end)
