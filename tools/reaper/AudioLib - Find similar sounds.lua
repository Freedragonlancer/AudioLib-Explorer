-- tools/reaper/AudioLib - Find similar sounds.lua
-- @description AudioLib - Find similar sounds from the selected item or its time selection
-- @version 1.0
-- @about Active take before FX. The matching AudioLib desktop must be running.
local r = reaper
local win = r.GetOS():match("^Win") ~= nil
local ns = "AudioLibExplorer.Timbre"
local function executable()
  local path = os.getenv("AUDIOLIB_CLI") or r.GetExtState(ns,"cli")
  if path == "" or not r.file_exists(path) then
    local ok, chosen = r.GetUserFileNameForRead("", "Choose AudioLibCli", win and "exe" or "")
    if not ok then return end
    path = chosen
    if not path:lower():match(win and "[/\\]audiolibcli%.exe$" or "/audiolibcli$") then
      error("Select the AudioLibCli executable.",0)
    end
    r.SetExtState(ns,"cli",path,true)
  end
  return path
end
local function quote(path)
  if path:find('[%c"$]') or path:find(string.char(96),1,true) then error("Unsupported character in path.",0) end
  return '"'..path..'"'
end
local function send()
  if r.CountSelectedMediaItems(0) ~= 1 then error("Select one audio item and an optional time range.",0) end
  local item = r.GetSelectedMediaItem(0,0)
  local take = r.GetActiveTake(item)
  if not take or r.TakeIsMIDI(take) then error("Select an audio take.",0) end
  local start = r.GetMediaItemInfo_Value(item,"D_POSITION")
  local finish = start + r.GetMediaItemInfo_Value(item,"D_LENGTH")
  local a,b = r.GetSet_LoopTimeRange(false,false,0,0,false)
  if b <= a then a,b = start,finish end
  a,b = math.max(a,start),math.min(b,finish)
  if b <= a then error("The time selection misses the selected item.",0) end
  if b-a > 120 then error("Select up to two minutes of the item.",0) end
  local exe = executable()
  if not exe then return end
  local temp = os.getenv("TEMP") or os.getenv("TMPDIR") or r.GetResourcePath()
  local wav = temp.."/AudioLib-"..r.genGuid(""):gsub("[^%x]","")..".wav"
  if r.file_exists(wav) then error("The temporary file already exists.",0) end
  local command = quote(exe).." agent timbre send --paths "..quote(wav)
  local accessor = r.CreateTakeAudioAccessor(take)
  if not accessor then error("Cannot open the selected take.",0) end
  local output
  local ok, why = pcall(function()
    local sr, frames, block = 16000, math.floor((b-a)*16000+0.5), 4096
    local channels = math.min(2,math.max(1,r.GetMediaSourceNumChannels(r.GetMediaItemTake_Source(take))))
    local size = frames*channels*4
    local base = r.GetAudioAccessorStartTime(accessor) + a-start
    if frames<1 then error("Selection too short.",0) end
    output = assert(io.open(wav,"wb"))
    assert(output:write(string.pack("<c4I4c4c4I4I2I2I4I4I2I2c4I4",
      "RIFF",36+size,"WAVE","fmt ",16,3,channels,sr,sr*channels*4,channels*4,32,"data",size)))
    local buffer = r.new_array(block*channels)
    local heard = false
    for pos=0,frames-1,block do
      local n=math.min(block,frames-pos)
      buffer.clear()
      local result=r.GetAudioAccessorSamples(accessor,sr,channels,base+pos/sr,n,buffer)
      if result<0 then error("Cannot read the take.",0) end
      if result>0 then heard=true end
      local values=buffer.table(1,n*channels)
      for i=1,#values do values[i]=string.pack("<f",values[i]) end
      assert(output:write(table.concat(values)))
    end
    if not heard then error("No audio in this range.",0) end
    assert(output:close())
    output=nil
  end)
  r.DestroyAudioAccessor(accessor)
  if output then pcall(function() output:close() end) end
  if ok then
    ok,why=pcall(function()
      local response = r.ExecProcess(command,30000)
      if not response or not response:match("^0[\r\n]") or not response:find('"accepted":true',1,true) then
        local msg = response and response:match('"error":"([^"]+)"')
        error(msg or "Open the matching AudioLib desktop, check your selection and try again.",0)
      end
    end)
  end
  local removed=os.remove(wav)
  if not ok then error(why,0) end
  if not removed then error("Could not remove temporary audio "..wav,0) end
end
local ok,why=pcall(send)
if not ok then r.ShowMessageBox(tostring(why),"AudioLib · Find similar sounds",0) end
r.defer(function() end)
