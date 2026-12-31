-- What both commands share. Fotarka itself does all work on files; this only says which photos.
local LrApplication = import 'LrApplication'
local LrDialogs = import 'LrDialogs'
local LrFileUtils = import 'LrFileUtils'
local LrPathUtils = import 'LrPathUtils'
local LrTasks = import 'LrTasks'

local Work = {}
Work.NAME = 'Archived (Fotarka)'

-- The chosen photos, once per file: virtual copies share the file of their master.
function Work.chosen(wanted)
	local catalog = LrApplication.activeCatalog()
	if not catalog:getTargetPhoto() then return {}, {} end -- without a choice Lightroom would give all photos
	local paths, photos = {}, {}
	for _, photo in ipairs(catalog:getTargetPhotos()) do
		local path = photo:getRawMetadata('path')
		if path and wanted(path) then
			if not photos[path] then
				photos[path] = {}
				paths[#paths + 1] = path
			end
			table.insert(photos[path], photo)
		end
	end
	return paths, photos
end

-- Runs Fotarka, which shows its own progress. Gives { path = message }: an empty message means done.
function Work.run(what, paths)
	local exe = LrFileUtils.readFile(LrPathUtils.child(_PLUGIN.path, 'fotarka.txt'))
	exe = exe and exe:gsub('%s+$', '')
	if not exe or not LrFileUtils.exists(exe) then
		LrDialogs.message('Fotarka was not found.', 'Open Fotarka, then Tools > Lightroom plug-in, and install the plug-in again.', 'critical')
		return nil
	end
	local folder = LrPathUtils.getStandardFilePath('temp')
	local list = LrFileUtils.chooseUniqueFileName(LrPathUtils.child(folder, 'fotarka_lightroom.txt'))
	local f = io.open(list, 'wb')
	if not f then
		LrDialogs.message('The list of photos could not be written.', list, 'critical')
		return nil
	end
	f:write(table.concat(paths, '\n'), '\n')
	f:close()
	local result = list .. '.result'
	LrTasks.execute('""' .. exe .. '" --lightroom ' .. what .. ' "' .. list .. '" "' .. result .. '""')
	local text = LrFileUtils.exists(result) and LrFileUtils.readFile(result)
	LrFileUtils.delete(list)
	if not text then
		LrDialogs.message('Fotarka stopped before it had finished.', 'No original was removed without being tested. To continue, select the same photos again.', 'warning')
		return nil
	end
	LrFileUtils.delete(result)
	local got = {}
	for line in text:gmatch('[^\r\n]+') do
		local path, message = line:match('^([^\t]*)\t(.*)$')
		if path then got[path] = message end
	end
	return got
end

-- Puts photos in our collection, or takes them out.
function Work.mark(photos, inside)
	if #photos == 0 then return end
	local catalog = LrApplication.activeCatalog()
	local collection
	catalog:withWriteAccessDo('Fotarka collection', function()
		collection = catalog:createCollection(Work.NAME, nil, true)
	end, { timeout = 30 })
	catalog:withWriteAccessDo(inside and 'Archive photos' or 'Bring photos back', function()
		if inside then collection:addPhotos(photos) else collection:removePhotos(photos) end
	end, { timeout = 30 })
end

-- One message about everything that happened.
function Work.report(done, got, word)
	local problems = {}
	for path, message in pairs(got) do
		if message ~= '' then problems[#problems + 1] = LrPathUtils.leafName(path) .. ': ' .. message end
	end
	table.sort(problems)
	local text = table.concat(problems, '\n', 1, math.min(#problems, 12))
	if #problems > 12 then text = text .. '\n... and ' .. (#problems - 12) .. ' more' end
	LrDialogs.message(done .. ' photo(s) ' .. word .. (#problems > 0 and ', ' .. #problems .. ' left as they were' or '') .. '.', text, #problems > 0 and 'warning' or 'info')
end

return Work
