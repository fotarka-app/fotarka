local LrDialogs = import 'LrDialogs'
local LrFileUtils = import 'LrFileUtils'
local LrFunctionContext = import 'LrFunctionContext'
local Work = require 'Work'

LrFunctionContext.postAsyncTaskWithContext('Fotarka bring back', function(context)
	LrDialogs.attachErrorDialogToFunctionContext(context)
	local paths, photos = Work.chosen(function(p) return not LrFileUtils.exists(p) and (LrFileUtils.exists(p .. '.fka') or LrFileUtils.exists(p .. '.arwz')) end)
	if #paths == 0 then
		LrDialogs.message('None of the selected photos is archived.', 'An archived photo is missing from its folder and has a .fka file there instead.', 'info')
		return
	end
	local got = Work.run('bring', paths)
	if not got then return end
	local done, marked = 0, {}
	for path, message in pairs(got) do
		if message == '' and photos[path] then
			done = done + 1
			for _, p in ipairs(photos[path]) do marked[#marked + 1] = p end
		end
	end
	Work.mark(marked, false)
	Work.report(done, got, 'are back')
end)
